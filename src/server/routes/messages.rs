use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use serde::Deserialize;
use uuid::Uuid;

use crate::server::routes::AppState;
use crate::server::store::AppError;
use crate::server::zip_stream::create_streaming_zip_body;
use crate::shared::format::{
    extension_from_mime_or_path, sanitize_download_filename, slugify_ascii,
};
use crate::shared::models::{
    BulkMessageRequest, BulkMessageResponse, DashboardStats, DeleteConfirmRequest,
    GenericOkResponse, Message, MessageDetailResponse, MessageListResponse, MessagePatchRequest,
    MessageQuery, MessageSort, MessageStatus, ZipDownloadRequest, ZipScope,
};

#[derive(Debug, Deserialize)]
pub struct MessageQueryParams {
    pub status: Option<String>,
    pub search: Option<String>,
    pub filter: Option<String>,
    pub tag: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub sort: Option<String>,
    pub page: Option<usize>,
    pub per_page: Option<usize>,
}

pub async fn get_stats(State(state): State<AppState>) -> Result<Json<DashboardStats>, AppError> {
    let stats = state.store.get_dashboard_stats().await?;
    Ok(Json(stats))
}

pub async fn list_messages(
    State(state): State<AppState>,
    Query(params): Query<MessageQueryParams>,
) -> Result<Json<MessageListResponse>, AppError> {
    let status = match params.status.as_deref() {
        Some("trashed") => Some(MessageStatus::Trashed),
        _ => Some(MessageStatus::Active),
    };
    let sort = params
        .sort
        .as_deref()
        .map(MessageSort::from_str_param);

    let query = MessageQuery {
        status,
        search: params.search,
        filter: params.filter,
        tag: params.tag,
        date_from: params.date_from,
        date_to: params.date_to,
        sort,
        page: params.page,
        per_page: params.per_page,
    };

    let res = state.store.list_messages(query).await?;
    Ok(Json(res))
}

pub async fn get_message_detail(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<MessageDetailResponse>, AppError> {
    let message = state
        .store
        .get_message(id)
        .await?
        .ok_or_else(|| AppError::NotFound("Ce message n'existe pas.".to_string()))?;

    let signed_url = state
        .store
        .create_signed_media_url(&message.storage_path, 600)
        .await?;

    let guest = if let Some(gid) = message.guest_id {
        state.store.get_guest(gid).await?
    } else {
        None
    };

    Ok(Json(MessageDetailResponse {
        message,
        signed_url,
        guest,
    }))
}

pub async fn patch_message(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(payload): Json<MessagePatchRequest>,
) -> Result<Json<Message>, AppError> {
    if let Some(ref note) = payload.private_note
        && note.len() > 5000
    {
        return Err(AppError::BadRequest(
            "La note privée ne peut pas dépasser 5 000 caractères.".to_string(),
        ));
    }
    if let Some(ref tags) = payload.tags
        && tags.len() > 20
    {
        return Err(AppError::BadRequest(
            "Maximum 20 tags par message.".to_string(),
        ));
    }

    let updated = state.store.patch_message(id, payload).await?;
    Ok(Json(updated))
}

pub async fn bulk_messages(
    State(state): State<AppState>,
    Json(payload): Json<BulkMessageRequest>,
) -> Result<Json<BulkMessageResponse>, AppError> {
    if payload.ids.is_empty() {
        return Err(AppError::BadRequest(
            "Aucun message sélectionné.".to_string(),
        ));
    }
    let updated_count = state.store.bulk_messages(payload).await?;
    Ok(Json(BulkMessageResponse { updated_count }))
}

pub async fn delete_message(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    payload: Option<Json<DeleteConfirmRequest>>,
) -> Result<Json<GenericOkResponse>, AppError> {
    if let Some(Json(confirm)) = payload
        && confirm.confirmation.trim() != "SUPPRIMER"
    {
        return Err(AppError::BadRequest(
            "Tapez exactement SUPPRIMER pour confirmer la suppression définitive.".to_string(),
        ));
    }

    state.store.delete_message_permanently(id).await?;
    Ok(Json(GenericOkResponse {
        ok: true,
        message: "Le message et son fichier ont été supprimés définitivement.".to_string(),
    }))
}

pub async fn download_single_message(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    let msg = state
        .store
        .get_message(id)
        .await?
        .ok_or_else(|| AppError::NotFound("Message introuvable.".to_string()))?;

    let config = state.store.get_config().await?;
    let ext = extension_from_mime_or_path(&msg.original_mime_type, &msg.storage_path);
    let filename = sanitize_download_filename(
        &config.partner_one,
        &config.partner_two,
        &msg.guest_name,
        msg.created_at,
        &ext,
    );

    let (stream, len, mime) = state.store.open_media_stream(&msg.storage_path).await?;
    let _ = state.store.log_download("single", &[id], false, 1).await;

    let mut resp = Body::from_stream(stream).into_response();
    *resp.status_mut() = StatusCode::OK;

    if let Ok(val) = HeaderValue::from_str(&mime) {
        resp.headers_mut().insert(header::CONTENT_TYPE, val);
    }
    if let Some(size) = len
        && let Ok(val) = HeaderValue::from_str(&size.to_string())
    {
        resp.headers_mut().insert(header::CONTENT_LENGTH, val);
    }
    if let Ok(val) = HeaderValue::from_str(&format!("attachment; filename=\"{filename}\"")) {
        resp.headers_mut().insert(header::CONTENT_DISPOSITION, val);
    }
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-store"));

    Ok(resp)
}

pub async fn download_zip(
    State(state): State<AppState>,
    Json(payload): Json<ZipDownloadRequest>,
) -> Result<impl IntoResponse, AppError> {
    if matches!(payload.scope, ZipScope::Selection) && payload.ids.is_empty() {
        return Err(AppError::BadRequest(
            "Sélectionnez au moins un message à télécharger.".to_string(),
        ));
    }

    let messages = state
        .store
        .list_messages_for_zip(payload.scope.clone(), &payload.ids, payload.audio_only)
        .await?;

    if messages.is_empty() {
        return Err(AppError::BadRequest(
            "Aucun message correspondant à cette sélection.".to_string(),
        ));
    }

    let config = state.store.get_config().await?;
    let p1 = slugify_ascii(&config.partner_one);
    let p2 = slugify_ascii(&config.partner_two);
    let today = Utc::now().format("%Y-%m-%d");
    let zip_filename = format!("{p1}-{p2}_Voeux_{today}.zip");

    let kind = match payload.scope {
        ZipScope::Selection => "zip_selection",
        ZipScope::Favorites => "zip_favorites",
        ZipScope::All => "zip_all",
    };
    let logged_ids: Vec<Uuid> = messages.iter().map(|m| m.id).collect();
    let _ = state
        .store
        .log_download(kind, &logged_ids, payload.audio_only, messages.len())
        .await;

    let body = create_streaming_zip_body(state.store.clone(), config, messages)?;
    let mut resp = body.into_response();
    *resp.status_mut() = StatusCode::OK;
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("application/zip"));
    if let Ok(val) = HeaderValue::from_str(&format!("attachment; filename=\"{zip_filename}\"")) {
        resp.headers_mut().insert(header::CONTENT_DISPOSITION, val);
    }
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    Ok(resp)
}
