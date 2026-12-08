use std::time::Duration;

use axum::body::Body;
use axum::extract::{ConnectInfo, Extension, Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use bytes::Bytes;
use chrono::Utc;
use hex::ToHex;
use rand::RngCore;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::server::auth::{client_ip_from_request, verify_media_token};
use crate::server::routes::AppState;
use crate::server::store::AppError;
use crate::shared::format::{
    clean_extension_from_mime, is_allowed_guest_mime, sanitize_guest_name,
};
use crate::shared::models::{
    CollectionState, GenericOkResponse, GuestMessageItem, GuestPatchRequest, GuestStatus,
    LinkOpenRequest, LinkOpenResponse, MediaType, Message, MessageStatus, MyMessagePatchRequest,
    MyMessagesResponse, PublicConfigResponse, UploadCompleteRequest, UploadCompleteResponse,
    UploadInitRequest, UploadInitResponse, WeddingConfig,
};

#[derive(Debug, Deserialize)]
pub struct PublicConfigQuery {
    pub slug: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct MyMessageQuery {
    pub id: Option<Uuid>,
}

fn hash_token_sha256(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    digest.encode_hex::<String>()
}

fn hash_ip_salted(ip: &str, salt: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(salt.as_bytes());
    hasher.update(b":");
    hasher.update(ip.as_bytes());
    hasher.finalize().encode_hex::<String>()
}

fn generate_random_edit_token() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    bytes.encode_hex::<String>()
}

fn is_valid_edit_token_format(token: &str) -> bool {
    token.len() == 64 && token.chars().all(|c| c.is_ascii_hexdigit())
}

fn collection_state_for(cfg: &WeddingConfig) -> CollectionState {
    let now = Utc::now();
    if let Some(opens) = cfg.opens_at
        && now < opens
    {
        return CollectionState::BeforeOpen;
    }
    if let Some(closes) = cfg.closes_at
        && now > closes
    {
        return CollectionState::Closed;
    }
    CollectionState::Open
}

fn check_public_rate_limit(state: &AppState, ip: &str) -> Result<(), AppError> {
    if let Err(retry) = state
        .public_rate_limiter
        .check(&format!("pub:{ip}"), 30, Duration::from_secs(60))
    {
        return Err(AppError::TooManyRequests {
            message: "Beaucoup de requêtes reçues. Patientez quelques secondes avant de réessayer.".to_string(),
            retry_after_seconds: retry,
        });
    }
    Ok(())
}

fn check_upload_init_rate_limit(state: &AppState, ip: &str) -> Result<(), AppError> {
    if let Err(retry) = state
        .public_rate_limiter
        .check(&format!("init:{ip}"), 10, Duration::from_secs(3600))
    {
        return Err(AppError::TooManyRequests {
            message: "Vous avez envoyé plusieurs essais récemment. Merci de patienter un moment avant de réessayer.".to_string(),
            retry_after_seconds: retry,
        });
    }
    Ok(())
}

fn extract_edit_token(headers: &HeaderMap) -> Result<String, AppError> {
    let raw = headers
        .get("x-edit-token")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .unwrap_or("");
    if !is_valid_edit_token_format(raw) {
        return Err(AppError::Unauthorized(
            "Jeton d'invité absent ou invalide.".to_string(),
        ));
    }
    Ok(raw.to_string())
}

pub async fn get_public_config(
    State(state): State<AppState>,
    connect_info: Option<Extension<ConnectInfo<std::net::SocketAddr>>>,
    headers: HeaderMap,
    Query(query): Query<PublicConfigQuery>,
) -> Result<Json<PublicConfigResponse>, AppError> {
    let ip = client_ip_from_request(&headers, connect_info.as_ref().map(|e| &e.0));
    check_public_rate_limit(&state, &ip)?;

    let cfg = state.store.get_config().await?;
    let collection_state = collection_state_for(&cfg);
    let has_cover = cfg.cover_image_url.is_some();

    let guest_name_hint = if let Some(ref slug) = query.slug {
        let trimmed = slug.trim();
        if !trimmed.is_empty() {
            state
                .store
                .find_guest_by_slug(trimmed)
                .await?
                .map(|g| g.name)
        } else {
            None
        }
    } else {
        None
    };

    Ok(Json(PublicConfigResponse {
        partner_one: cfg.partner_one,
        partner_two: cfg.partner_two,
        wedding_date: cfg.wedding_date,
        has_cover_image: has_cover,
        cover_url: if has_cover {
            Some("/api/public/cover".to_string())
        } else {
            None
        },
        welcome_message: cfg.welcome_message,
        opens_at: cfg.opens_at,
        closes_at: cfg.closes_at,
        collection_state,
        max_duration_seconds: cfg.max_duration_seconds,
        suggested_themes: cfg.suggested_themes,
        max_messages_per_guest: cfg.max_messages_per_guest,
        max_audio_size_bytes: state.config.max_audio_size_bytes,
        max_video_size_bytes: state.config.max_video_size_bytes,
        public_slug: cfg.public_slug,
        theme_overrides: cfg.theme_overrides,
        turnstile_site_key: state.config.turnstile_site_key.clone(),
        guest_name_hint,
    }))
}

pub async fn get_public_cover(State(state): State<AppState>) -> Result<Response, AppError> {
    let cfg = state.store.get_config().await?;
    let Some(path) = cfg.cover_image_url else {
        return Err(AppError::NotFound("Aucune photo de couverture.".to_string()));
    };
    let (stream, len, mime) = state.store.open_media_stream(&path).await?;
    let mut resp = Body::from_stream(stream).into_response();
    *resp.status_mut() = StatusCode::OK;
    if let Ok(v) = HeaderValue::from_str(&mime) {
        resp.headers_mut().insert(header::CONTENT_TYPE, v);
    }
    if let Some(l) = len
        && let Ok(v) = HeaderValue::from_str(&l.to_string())
    {
        resp.headers_mut().insert(header::CONTENT_LENGTH, v);
    }
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=300"),
    );
    Ok(resp)
}

pub async fn record_link_open(
    State(state): State<AppState>,
    connect_info: Option<Extension<axum::extract::ConnectInfo<std::net::SocketAddr>>>,
    headers: HeaderMap,
    Json(payload): Json<LinkOpenRequest>,
) -> Result<Json<LinkOpenResponse>, AppError> {
    let ip = client_ip_from_request(&headers, connect_info.as_ref().map(|e| &e.0));
    check_public_rate_limit(&state, &ip)?;

    let sid = payload.session_id.trim();
    if sid.len() < 8 || sid.len() > 128 {
        return Err(AppError::BadRequest("Session invalide.".to_string()));
    }

    let count = state.store.record_link_open(sid).await?;

    if let Some(ref slug) = payload.guest_slug
        && let Ok(Some(g)) = state.store.find_guest_by_slug(slug.trim()).await
        && matches!(g.status, GuestStatus::Invited | GuestStatus::LinkSent)
    {
        let _ = state
            .store
            .patch_guest(
                g.id,
                GuestPatchRequest {
                    name: None,
                    email: None,
                    phone: None,
                    status: Some(GuestStatus::Opened),
                },
            )
            .await;
    }

    Ok(Json(LinkOpenResponse {
        ok: true,
        link_opens_count: count,
    }))
}

async fn verify_turnstile_if_enabled(
    state: &AppState,
    token: Option<&str>,
    ip: &str,
) -> Result<(), AppError> {
    let Some(ref secret) = state.config.turnstile_secret_key else {
        return Ok(());
    };
    let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(AppError::BadRequest(
            "Vérification anti-robot manquante. Rechargez la page puis réessayez.".to_string(),
        ));
    };

    let client = reqwest::Client::new();
    let resp = client
        .post("https://challenges.cloudflare.com/turnstile/v0/siteverify")
        .form(&[
            ("secret", secret.as_str()),
            ("response", tok),
            ("remoteip", ip),
        ])
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("Turnstile HTTP : {e}")))?;

    #[derive(Deserialize)]
    struct TurnstileResp {
        success: bool,
    }
    let parsed: TurnstileResp = resp
        .json()
        .await
        .unwrap_or(TurnstileResp { success: false });

    if !parsed.success {
        return Err(AppError::BadRequest(
            "La vérification de sécurité a échoué. Merci de réessayer.".to_string(),
        ));
    }
    Ok(())
}

pub async fn upload_init(
    State(state): State<AppState>,
    connect_info: Option<Extension<axum::extract::ConnectInfo<std::net::SocketAddr>>>,
    headers: HeaderMap,
    Json(payload): Json<UploadInitRequest>,
) -> Result<Json<UploadInitResponse>, AppError> {
    let ip = client_ip_from_request(&headers, connect_info.as_ref().map(|e| &e.0));
    check_public_rate_limit(&state, &ip)?;
    check_upload_init_rate_limit(&state, &ip)?;

    // Honeypot invisible
    if let Some(ref trap) = payload.website
        && !trap.trim().is_empty()
    {
        return Err(AppError::BadRequest(
            "Envoi refusé par la protection anti-spam.".to_string(),
        ));
    }

    verify_turnstile_if_enabled(&state, payload.turnstile_token.as_deref(), &ip).await?;

    let cfg = state.store.get_config().await?;
    match collection_state_for(&cfg) {
        CollectionState::BeforeOpen => {
            return Err(AppError::BadRequest(
                "La collecte des messages n'est pas encore ouverte.".to_string(),
            ));
        }
        CollectionState::Closed => {
            return Err(AppError::BadRequest(
                "Les messages sont clos pour ce mariage.".to_string(),
            ));
        }
        CollectionState::Open => {}
    }

    let guest_name = sanitize_guest_name(&payload.guest_name)
        .map_err(|msg| AppError::BadRequest(msg.to_string()))?;

    if !is_allowed_guest_mime(&payload.original_mime_type, payload.media_type) {
        return Err(AppError::BadRequest(
            "Format de fichier non reconnu. Utilisez un enregistrement audio ou vidéo standard."
                .to_string(),
        ));
    }

    let max_bytes = match payload.media_type {
        MediaType::Audio => state.config.max_audio_size_bytes,
        MediaType::Video => state.config.max_video_size_bytes,
    };
    if payload.size_bytes <= 0 || payload.size_bytes as u64 > max_bytes {
        let max_mo = max_bytes / (1024 * 1024);
        return Err(AppError::BadRequest(format!(
            "Votre fichier est trop volumineux (maximum {max_mo} Mo)."
        )));
    }

    let edit_token = match payload.edit_token.as_deref().map(str::trim) {
        Some(t) if is_valid_edit_token_format(t) => t.to_string(),
        _ => generate_random_edit_token(),
    };
    let edit_token_hash = hash_token_sha256(&edit_token);

    // Vérifie la limite de messages par invité (sauf remplacement d'un message existant)
    if payload.replace_message_id.is_none() {
        let existing_count = state
            .store
            .count_active_messages_by_edit_token(&edit_token_hash)
            .await?;
        if existing_count >= cfg.max_messages_per_guest as usize {
            return Err(AppError::BadRequest(format!(
                "Vous avez déjà envoyé {} messages. Vous pouvez remplacer l'un d'eux depuis l'accueil.",
                cfg.max_messages_per_guest
            )));
        }
    }

    let message_id = Uuid::new_v4();
    let ext = clean_extension_from_mime(&payload.original_mime_type, payload.media_type);
    let storage_path = format!("messages/{message_id}.{ext}");

    let guest_id = if let Some(ref slug) = payload.guest_slug {
        state
            .store
            .find_guest_by_slug(slug.trim())
            .await?
            .map(|g| g.id)
    } else {
        None
    };

    let clean_relation = payload
        .relation
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 40)
        .map(|s| s.to_string());

    let mut tags = Vec::new();
    if let Some(ref rel) = clean_relation {
        tags.push(rel.to_lowercase());
    }

    let clean_prompt = payload
        .theme_prompt
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 140)
        .map(|s| s.to_string());

    let now = Utc::now();
    let pending_msg = Message {
        id: message_id,
        guest_id,
        guest_name,
        media_type: payload.media_type,
        storage_path: storage_path.clone(),
        normalized_path: None,
        original_mime_type: payload.original_mime_type.trim().to_string(),
        duration_seconds: payload
            .duration_seconds
            .clamp(1, cfg.max_duration_seconds.max(600)),
        size_bytes: payload.size_bytes,
        theme_prompt: clean_prompt,
        waveform_peaks: None,
        is_favorite: false,
        tags,
        private_note: String::new(),
        listened: false,
        status: MessageStatus::Pending,
        trashed_at: None,
        relation: clean_relation,
        replaced_by: None,
        created_at: now,
        updated_at: now,
    };

    let ip_hash = hash_ip_salted(&ip, &state.config.session_secret);
    let user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .chars()
        .take(240)
        .collect::<String>();

    state
        .store
        .create_pending_message(pending_msg, edit_token_hash, ip_hash, user_agent)
        .await?;

    let target = state.store.create_signed_upload_target(&storage_path).await?;

    Ok(Json(UploadInitResponse {
        message_id,
        edit_token,
        storage_path,
        signed_upload_url: target.signed_upload_url,
        tus_endpoint: target.tus_endpoint,
        tus_token: target.tus_token,
        chunk_size_bytes: 6 * 1024 * 1024,
        bucket_name: "voeux".to_string(),
    }))
}

pub async fn upload_complete(
    State(state): State<AppState>,
    connect_info: Option<Extension<axum::extract::ConnectInfo<std::net::SocketAddr>>>,
    headers: HeaderMap,
    Json(payload): Json<UploadCompleteRequest>,
) -> Result<Json<UploadCompleteResponse>, AppError> {
    let ip = client_ip_from_request(&headers, connect_info.as_ref().map(|e| &e.0));
    check_public_rate_limit(&state, &ip)?;

    if !is_valid_edit_token_format(payload.edit_token.trim()) {
        return Err(AppError::Unauthorized("Jeton d'envoi invalide.".to_string()));
    }
    let edit_token_hash = hash_token_sha256(payload.edit_token.trim());

    let msg = state
        .store
        .get_message(payload.message_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Message introuvable.".to_string()))?;

    if msg.status != MessageStatus::Pending && msg.status != MessageStatus::Active {
        return Err(AppError::BadRequest(
            "Ce message ne peut plus être finalisé.".to_string(),
        ));
    }

    let obj_info = state
        .store
        .verify_uploaded_object(&msg.storage_path)
        .await?
        .ok_or_else(|| {
            AppError::BadRequest(
                "Le fichier n'a pas encore fini d'arriver. Patientez un instant puis réessayez."
                    .to_string(),
            )
        })?;

    let (actual_size, actual_mime) = obj_info;
    let max_bytes = match msg.media_type {
        MediaType::Audio => state.config.max_audio_size_bytes,
        MediaType::Video => state.config.max_video_size_bytes,
    };
    if actual_size == 0 || actual_size > max_bytes {
        return Err(AppError::BadRequest(
            "La taille du fichier envoyé est invalide.".to_string(),
        ));
    }

    if let Some(ref mime) = actual_mime
        && mime != "application/octet-stream"
        && !is_allowed_guest_mime(mime, msg.media_type)
    {
        return Err(AppError::BadRequest(
            "Le type réel du fichier ne correspond pas à un média autorisé.".to_string(),
        ));
    }

    let clean_peaks = payload.waveform_peaks.map(|list| {
        list.into_iter()
            .take(96)
            .map(|v| v.clamp(0.05, 1.0))
            .collect::<Vec<_>>()
    });

    let activated = state
        .store
        .complete_pending_message(
            payload.message_id,
            &edit_token_hash,
            actual_size as i64,
            payload.duration_seconds,
            clean_peaks,
            payload.replace_message_id,
            payload.guest_slug.as_deref(),
        )
        .await?;

    let signed_url = state
        .store
        .create_public_signed_media_url(&activated.storage_path, 600)
        .await?;

    Ok(Json(UploadCompleteResponse {
        message: activated,
        signed_url,
    }))
}

pub async fn get_my_messages(
    State(state): State<AppState>,
    connect_info: Option<Extension<axum::extract::ConnectInfo<std::net::SocketAddr>>>,
    headers: HeaderMap,
) -> Result<Json<MyMessagesResponse>, AppError> {
    let ip = client_ip_from_request(&headers, connect_info.as_ref().map(|e| &e.0));
    check_public_rate_limit(&state, &ip)?;

    let token = extract_edit_token(&headers)?;
    let hash = hash_token_sha256(&token);
    let cfg = state.store.get_config().await?;
    let msgs = state.store.list_messages_by_edit_token(&hash).await?;

    let mut items = Vec::with_capacity(msgs.len());
    for m in msgs {
        let signed_url = state
            .store
            .create_public_signed_media_url(&m.storage_path, 600)
            .await?;
        items.push(GuestMessageItem {
            message: m,
            signed_url,
        });
    }

    Ok(Json(MyMessagesResponse {
        items,
        max_messages_per_guest: cfg.max_messages_per_guest,
        collection_state: collection_state_for(&cfg),
    }))
}

pub async fn patch_my_message(
    State(state): State<AppState>,
    connect_info: Option<Extension<axum::extract::ConnectInfo<std::net::SocketAddr>>>,
    headers: HeaderMap,
    Query(query): Query<MyMessageQuery>,
    Json(mut payload): Json<MyMessagePatchRequest>,
) -> Result<Json<Message>, AppError> {
    let ip = client_ip_from_request(&headers, connect_info.as_ref().map(|e| &e.0));
    check_public_rate_limit(&state, &ip)?;

    let token = extract_edit_token(&headers)?;
    let hash = hash_token_sha256(&token);
    let cfg = state.store.get_config().await?;
    if collection_state_for(&cfg) != CollectionState::Open {
        return Err(AppError::BadRequest(
            "La collecte est close, il n'est plus possible de modifier ce message.".to_string(),
        ));
    }

    let id = query
        .id
        .ok_or_else(|| AppError::BadRequest("Identifiant de message manquant.".to_string()))?;

    if let Some(ref name) = payload.guest_name {
        payload.guest_name = Some(
            sanitize_guest_name(name).map_err(|m| AppError::BadRequest(m.to_string()))?,
        );
    }

    let updated = state
        .store
        .patch_message_by_edit_token(id, &hash, payload)
        .await?;
    Ok(Json(updated))
}

pub async fn delete_my_message(
    State(state): State<AppState>,
    connect_info: Option<Extension<axum::extract::ConnectInfo<std::net::SocketAddr>>>,
    headers: HeaderMap,
    Query(query): Query<MyMessageQuery>,
) -> Result<Json<GenericOkResponse>, AppError> {
    let ip = client_ip_from_request(&headers, connect_info.as_ref().map(|e| &e.0));
    check_public_rate_limit(&state, &ip)?;

    let token = extract_edit_token(&headers)?;
    let hash = hash_token_sha256(&token);
    let cfg = state.store.get_config().await?;
    if collection_state_for(&cfg) != CollectionState::Open {
        return Err(AppError::BadRequest(
            "La collecte est close, ce message ne peut plus être supprimé.".to_string(),
        ));
    }

    let id = query
        .id
        .ok_or_else(|| AppError::BadRequest("Identifiant de message manquant.".to_string()))?;

    state.store.delete_message_by_edit_token(id, &hash).await?;
    Ok(Json(GenericOkResponse {
        ok: true,
        message: "Votre message a bien été supprimé.".to_string(),
    }))
}

pub async fn upload_local_signed_object(
    State(state): State<AppState>,
    Path(token): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<GenericOkResponse>, AppError> {
    let storage_path = verify_media_token(&token, &state.config.session_secret)?;
    let mime = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream");

    if body.is_empty() || body.len() as u64 > state.config.max_video_size_bytes {
        return Err(AppError::BadRequest(
            "Taille du fichier non autorisée.".to_string(),
        ));
    }

    state
        .store
        .upload_object(&storage_path, body, mime)
        .await?;

    Ok(Json(GenericOkResponse {
        ok: true,
        message: "Fichier reçu.".to_string(),
    }))
}

pub async fn serve_public_signed_media(
    State(state): State<AppState>,
    Path(token): Path<String>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    crate::server::routes::serve_signed_media_by_token(state, token, headers).await
}
