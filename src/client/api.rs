use gloo_net::http::Request;
use serde::de::DeserializeOwned;
use serde::Serialize;
use uuid::Uuid;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{Blob, FormData, HtmlAnchorElement, RequestCredentials, RequestInit, Response, Url};

use crate::shared::format::percent_encode_component;
use crate::shared::models::{
    ApiErrorBody, BulkMessageRequest, BulkMessageResponse, DashboardStats, DeleteConfirmRequest,
    GenericOkResponse, Guest, GuestCreateRequest, GuestImportRequest, GuestImportResponse,
    GuestListResponse, GuestPatchRequest, LoginRequest, LoginResponse, Message,
    MessageDetailResponse, MessageListResponse, MessagePatchRequest, MessageQuery, MessageStatus,
    PinChangeRequest, WeddingConfig, WeddingConfigPatchRequest, ZipDownloadRequest,
};

#[derive(Debug, Clone)]
pub struct ClientError {
    pub status: u16,
    pub message: String,
    pub retry_after_seconds: Option<i64>,
}

fn handle_unauthorized_redirect(status: u16) {
    if status == 401
        && let Some(win) = web_sys::window()
        && let Ok(pathname) = win.location().pathname()
        && !pathname.starts_with("/admin/login")
    {
        let _ = win.location().set_href("/admin/login");
    }
}

async fn parse_response<T: DeserializeOwned>(resp: gloo_net::http::Response) -> Result<T, ClientError> {
    let status = resp.status();
    handle_unauthorized_redirect(status);
    if resp.ok() {
        resp.json::<T>().await.map_err(|e| ClientError {
            status,
            message: format!("Réponse serveur invalide : {e}"),
            retry_after_seconds: None,
        })
    } else {
        let err_body = resp.json::<ApiErrorBody>().await.ok();
        Err(ClientError {
            status,
            message: err_body
                .as_ref()
                .map(|b| b.error.clone())
                .unwrap_or_else(|| format!("Erreur réseau ({status})")),
            retry_after_seconds: err_body.and_then(|b| b.retry_after_seconds),
        })
    }
}

async fn get_json<T: DeserializeOwned>(url: &str) -> Result<T, ClientError> {
    let resp = Request::get(url)
        .credentials(RequestCredentials::Include)
        .send()
        .await
        .map_err(|e| ClientError {
            status: 0,
            message: format!("Connexion impossible : {e}"),
            retry_after_seconds: None,
        })?;
    parse_response(resp).await
}

async fn post_json<B: Serialize, T: DeserializeOwned>(url: &str, body: &B) -> Result<T, ClientError> {
    let builder = Request::post(url)
        .credentials(RequestCredentials::Include)
        .json(body)
        .map_err(|e| ClientError {
            status: 0,
            message: format!("Sérialisation : {e}"),
            retry_after_seconds: None,
        })?;
    let resp = builder.send().await.map_err(|e| ClientError {
        status: 0,
        message: format!("Connexion impossible : {e}"),
        retry_after_seconds: None,
    })?;
    parse_response(resp).await
}

async fn patch_json<B: Serialize, T: DeserializeOwned>(url: &str, body: &B) -> Result<T, ClientError> {
    let builder = Request::patch(url)
        .credentials(RequestCredentials::Include)
        .json(body)
        .map_err(|e| ClientError {
            status: 0,
            message: format!("Sérialisation : {e}"),
            retry_after_seconds: None,
        })?;
    let resp = builder.send().await.map_err(|e| ClientError {
        status: 0,
        message: format!("Connexion impossible : {e}"),
        retry_after_seconds: None,
    })?;
    parse_response(resp).await
}

pub async fn login(req: LoginRequest) -> Result<LoginResponse, ClientError> {
    post_json("/api/admin/login", &req).await
}

pub async fn logout() -> Result<GenericOkResponse, ClientError> {
    post_json("/api/admin/logout", &serde_json::json!({})).await
}

pub async fn change_pin(req: PinChangeRequest) -> Result<GenericOkResponse, ClientError> {
    post_json("/api/admin/pin/change", &req).await
}

pub async fn get_stats() -> Result<DashboardStats, ClientError> {
    get_json("/api/admin/stats").await
}

pub async fn get_config() -> Result<WeddingConfig, ClientError> {
    get_json("/api/admin/config").await
}

pub async fn patch_config(req: WeddingConfigPatchRequest) -> Result<WeddingConfig, ClientError> {
    patch_json("/api/admin/config", &req).await
}

pub async fn list_messages(q: &MessageQuery) -> Result<MessageListResponse, ClientError> {
    let mut parts = Vec::new();
    let status_val = match q.status.unwrap_or(MessageStatus::Active) {
        MessageStatus::Active => "active",
        MessageStatus::Trashed => "trashed",
        MessageStatus::Pending => "pending",
    };
    parts.push(format!("status={status_val}"));
    if let Some(ref s) = q.search
        && !s.trim().is_empty()
    {
        parts.push(format!("search={}", percent_encode_component(s.trim())));
    }
    if let Some(ref f) = q.filter
        && !f.is_empty()
        && f != "all"
    {
        parts.push(format!("filter={}", percent_encode_component(f)));
    }
    if let Some(ref t) = q.tag
        && !t.trim().is_empty()
    {
        parts.push(format!("tag={}", percent_encode_component(t.trim())));
    }
    if let Some(ref df) = q.date_from
        && !df.trim().is_empty()
    {
        parts.push(format!("date_from={}", percent_encode_component(df.trim())));
    }
    if let Some(ref dt) = q.date_to
        && !dt.trim().is_empty()
    {
        parts.push(format!("date_to={}", percent_encode_component(dt.trim())));
    }
    if let Some(sort) = q.sort {
        parts.push(format!("sort={}", sort.as_str()));
    }
    if let Some(page) = q.page {
        parts.push(format!("page={page}"));
    }
    if let Some(per_page) = q.per_page {
        parts.push(format!("per_page={per_page}"));
    }

    let url = format!("/api/admin/messages?{}", parts.join("&"));
    get_json(&url).await
}

pub async fn get_message_detail(id: Uuid) -> Result<MessageDetailResponse, ClientError> {
    get_json(&format!("/api/admin/messages/{id}")).await
}

pub async fn patch_message(id: Uuid, req: MessagePatchRequest) -> Result<Message, ClientError> {
    patch_json(&format!("/api/admin/messages/{id}"), &req).await
}

pub async fn bulk_messages(req: BulkMessageRequest) -> Result<BulkMessageResponse, ClientError> {
    post_json("/api/admin/messages/bulk", &req).await
}

pub async fn delete_message_permanently(
    id: Uuid,
    confirmation: &str,
) -> Result<GenericOkResponse, ClientError> {
    let body = DeleteConfirmRequest {
        confirmation: confirmation.to_string(),
    };
    let builder = Request::delete(&format!("/api/admin/messages/{id}"))
        .credentials(RequestCredentials::Include)
        .json(&body)
        .map_err(|e| ClientError {
            status: 0,
            message: format!("Sérialisation : {e}"),
            retry_after_seconds: None,
        })?;
    let resp = builder.send().await.map_err(|e| ClientError {
        status: 0,
        message: format!("Connexion impossible : {e}"),
        retry_after_seconds: None,
    })?;
    parse_response(resp).await
}

pub async fn list_guests() -> Result<GuestListResponse, ClientError> {
    get_json("/api/admin/guests").await
}

pub async fn create_guest(req: GuestCreateRequest) -> Result<Guest, ClientError> {
    post_json("/api/admin/guests", &req).await
}

pub async fn patch_guest(id: Uuid, req: GuestPatchRequest) -> Result<Guest, ClientError> {
    patch_json(&format!("/api/admin/guests/{id}"), &req).await
}

pub async fn import_guests(csv_content: String) -> Result<GuestImportResponse, ClientError> {
    post_json("/api/admin/guests/import", &GuestImportRequest { csv_content }).await
}

pub async fn upload_cover_file(file: web_sys::File) -> Result<WeddingConfig, ClientError> {
    let form = FormData::new().map_err(|e| ClientError {
        status: 0,
        message: format!("FormData : {e:?}"),
        retry_after_seconds: None,
    })?;
    form.append_with_blob("file", &file).map_err(|e| ClientError {
        status: 0,
        message: format!("Ajout fichier : {e:?}"),
        retry_after_seconds: None,
    })?;

    let resp = Request::post("/api/admin/config/cover")
        .credentials(RequestCredentials::Include)
        .body(form)
        .map_err(|e| ClientError {
            status: 0,
            message: format!("Requête upload : {e}"),
            retry_after_seconds: None,
        })?
        .send()
        .await
        .map_err(|e| ClientError {
            status: 0,
            message: format!("Upload impossible : {e}"),
            retry_after_seconds: None,
        })?;
    parse_response(resp).await
}

/// Déclenche le téléchargement d'un ZIP généré en streaming côté serveur via POST + Blob URL.
pub async fn download_zip_archive(req: ZipDownloadRequest) -> Result<String, ClientError> {
    let win = web_sys::window().ok_or_else(|| ClientError {
        status: 0,
        message: "Fenêtre navigateur indisponible.".to_string(),
        retry_after_seconds: None,
    })?;
    let json_body = serde_json::to_string(&req).map_err(|e| ClientError {
        status: 0,
        message: format!("JSON : {e}"),
        retry_after_seconds: None,
    })?;

    let init = RequestInit::new();
    init.set_method("POST");
    init.set_credentials(RequestCredentials::Include);
    init.set_body(&wasm_bindgen::JsValue::from_str(&json_body));

    let headers = web_sys::Headers::new().map_err(|_| ClientError {
        status: 0,
        message: "Headers invalides".to_string(),
        retry_after_seconds: None,
    })?;
    let _ = headers.set("Content-Type", "application/json");
    init.set_headers(&headers);

    let js_resp = JsFuture::from(win.fetch_with_str_and_init("/api/admin/messages/download-zip", &init))
        .await
        .map_err(|e| ClientError {
            status: 0,
            message: format!("Erreur réseau ZIP : {e:?}"),
            retry_after_seconds: None,
        })?;

    let resp: Response = js_resp.dyn_into().map_err(|_| ClientError {
        status: 0,
        message: "Réponse ZIP invalide".to_string(),
        retry_after_seconds: None,
    })?;

    let status = resp.status();
    handle_unauthorized_redirect(status);

    if !resp.ok() {
        let text_js = JsFuture::from(resp.text().map_err(|_| ClientError {
            status,
            message: "Erreur ZIP".to_string(),
            retry_after_seconds: None,
        })?)
        .await
        .ok();
        let text = text_js.and_then(|v| v.as_string()).unwrap_or_default();
        let parsed = serde_json::from_str::<ApiErrorBody>(&text).ok();
        return Err(ClientError {
            status,
            message: parsed
                .map(|p| p.error)
                .unwrap_or_else(|| "Impossible de générer l'archive ZIP.".to_string()),
            retry_after_seconds: None,
        });
    }

    let filename = resp
        .headers()
        .get("content-disposition")
        .ok()
        .flatten()
        .and_then(|cd| {
            cd.split("filename=").nth(1).map(|s| s.trim_matches('"').to_string())
        })
        .unwrap_or_else(|| "Amir-Leslie_Voeux.zip".to_string());

    let blob_js = JsFuture::from(resp.blob().map_err(|_| ClientError {
        status,
        message: "Lecture du flux ZIP impossible.".to_string(),
        retry_after_seconds: None,
    })?)
    .await
    .map_err(|e| ClientError {
        status,
        message: format!("Flux ZIP interrompu : {e:?}"),
        retry_after_seconds: None,
    })?;

    let blob: Blob = blob_js.dyn_into().map_err(|_| ClientError {
        status,
        message: "Blob ZIP invalide".to_string(),
        retry_after_seconds: None,
    })?;

    let object_url = Url::create_object_url_with_blob(&blob).map_err(|_| ClientError {
        status,
        message: "Création du lien de téléchargement impossible.".to_string(),
        retry_after_seconds: None,
    })?;

    if let Some(doc) = win.document()
        && let Ok(el) = doc.create_element("a")
        && let Ok(anchor) = el.dyn_into::<HtmlAnchorElement>()
    {
        anchor.set_href(&object_url);
        anchor.set_download(&filename);
        if let Some(body) = doc.body() {
            let _ = body.append_child(&anchor);
            anchor.click();
            let _ = body.remove_child(&anchor);
        }
    }

    let _ = Url::revoke_object_url(&object_url);
    Ok(filename)
}

pub fn trigger_single_download(id: Uuid) {
    if let Some(win) = web_sys::window()
        && let Some(doc) = win.document()
        && let Ok(el) = doc.create_element("a")
        && let Ok(anchor) = el.dyn_into::<HtmlAnchorElement>()
    {
        anchor.set_href(&format!("/api/admin/messages/{id}/download"));
        anchor.set_download("");
        if let Some(body) = doc.body() {
            let _ = body.append_child(&anchor);
            anchor.click();
            let _ = body.remove_child(&anchor);
        }
    }
}
