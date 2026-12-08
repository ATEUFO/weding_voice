pub mod auth;
pub mod config;
pub mod guests;
pub mod messages;
pub mod public;
pub mod share;

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post, put};
use axum::{Json, Router};
use tokio::io::{AsyncReadExt, AsyncSeekExt, SeekFrom};
use tokio_util::io::ReaderStream;
use tower::ServiceExt;
use tower_http::compression::CompressionLayer;
use tower_http::services::{ServeDir, ServeFile};

use crate::server::auth::{require_api_auth, require_page_auth, verify_media_token};
use crate::server::config::ServerConfig;
use crate::server::rate_limit::SlidingRateLimiter;
use crate::server::store::{AppError, DataStore};

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<ServerConfig>,
    pub store: Arc<dyn DataStore>,
    pub public_rate_limiter: Arc<SlidingRateLimiter>,
}

pub fn build_router(state: AppState) -> Router {
    let dist_dir = state.config.dist_dir.clone();
    let index_html = dist_dir.join("index.html");

    let admin_api = Router::new()
        .route("/login", post(auth::login))
        .route("/logout", post(auth::logout))
        .route("/pin/change", post(auth::change_pin))
        .route("/stats", get(messages::get_stats))
        .route("/messages", get(messages::list_messages))
        .route("/messages/bulk", post(messages::bulk_messages))
        .route("/messages/download-zip", post(messages::download_zip))
        .route(
            "/messages/{id}",
            get(messages::get_message_detail)
                .patch(messages::patch_message)
                .delete(messages::delete_message),
        )
        .route(
            "/messages/{id}/download",
            get(messages::download_single_message),
        )
        .route("/guests", get(guests::list_guests).post(guests::create_guest))
        .route("/guests/{id}", patch(guests::patch_guest))
        .route("/guests/import", post(guests::import_guests))
        .route("/guests/export", get(guests::export_guests_csv))
        .route("/config", get(config::get_config).patch(config::patch_config))
        .route("/config/cover", post(config::upload_cover))
        .route("/media/{token}", get(serve_signed_media))
        .route("/qr.svg", get(share::qr_svg))
        .route("/qr.png", get(share::qr_png))
        .layer(DefaultBodyLimit::max(10 * 1024 * 1024))
        .layer(middleware::from_fn_with_state(state.clone(), require_api_auth));

    let public_api = Router::new()
        .route("/config", get(public::get_public_config))
        .route("/cover", get(public::get_public_cover))
        .route("/link-open", post(public::record_link_open))
        .route("/upload/init", post(public::upload_init))
        .route("/upload/complete", post(public::upload_complete))
        .route(
            "/my-message",
            get(public::get_my_messages)
                .patch(public::patch_my_message)
                .delete(public::delete_my_message),
        )
        .route(
            "/upload/local/{token}",
            put(public::upload_local_signed_object)
                .layer(DefaultBodyLimit::max(160 * 1024 * 1024)),
        )
        .route("/media/{token}", get(public::serve_public_signed_media));

    let admin_spa = Router::new()
        .route("/admin", get_service_html(index_html.clone()))
        .route("/admin/{*rest}", get_service_html(index_html.clone()))
        .route("/qr", get_service_html(index_html.clone()))
        .layer(middleware::from_fn_with_state(state.clone(), require_page_auth));

    Router::new()
        .route("/api/health", get(health_check))
        .route("/", get(share::serve_public_spa))
        .route("/voeux", get(share::serve_public_spa))
        .route("/voeux/{slug}", get(share::serve_public_spa))
        .route("/og-image.png", get(share::og_image_png))
        .route("/manifest.webmanifest", get(share::manifest_webmanifest))
        .route("/favicon.svg", get(share::favicon_svg))
        .route("/icon-192.png", get(share::pwa_icon_192))
        .route("/icon-512.png", get(share::pwa_icon_512))
        .nest("/api/admin", admin_api)
        .nest("/api/public", public_api)
        .merge(admin_spa)
        .fallback(serve_dist_or_public_spa)
        .layer(CompressionLayer::new())
        .with_state(state)
}

async fn serve_dist_or_public_spa(
    State(state): State<AppState>,
    req: axum::http::Request<Body>,
) -> Result<Response, AppError> {
    let path = req.uri().path().trim_start_matches('/');
    if !path.is_empty() && !path.contains("..") {
        let candidate = state.config.dist_dir.join(path);
        if candidate.is_file()
            && let Ok(resp) = ServeDir::new(&state.config.dist_dir).oneshot(req).await
        {
            return Ok(resp.into_response());
        }
    }
    share::serve_public_spa(State(state)).await
}

fn get_service_html(index_html: std::path::PathBuf) -> axum::routing::MethodRouter<AppState> {
    axum::routing::get_service(ServeFile::new(index_html))
}

async fn health_check(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "ok": true,
        "backend": if state.config.is_supabase_enabled() { "supabase" } else { "local_demo" }
    }))
}

async fn serve_signed_media(
    State(state): State<AppState>,
    Path(token): Path<String>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    serve_signed_media_by_token(state, token, headers).await
}

pub async fn serve_signed_media_by_token(
    state: AppState,
    token: String,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let storage_path = verify_media_token(&token, &state.config.session_secret)?;

    if let Some(local_path) = state.store.read_local_object_path(&storage_path) {
        let mut file = tokio::fs::File::open(&local_path)
            .await
            .map_err(|_| AppError::NotFound("Fichier média introuvable.".to_string()))?;
        let metadata = file
            .metadata()
            .await
            .map_err(|e| AppError::Internal(format!("Métadonnées média : {e}")))?;
        let total_len = metadata.len();
        let mime = guess_mime(&storage_path);

        if let Some(range_header) = headers.get(header::RANGE).and_then(|v| v.to_str().ok())
            && let Some((start, end)) = parse_byte_range(range_header, total_len)
        {
            let chunk_len = end - start + 1;
            file.seek(SeekFrom::Start(start))
                .await
                .map_err(|e| AppError::Internal(format!("Seek média : {e}")))?;
            let limited = file.take(chunk_len);
            let stream = ReaderStream::new(limited);
            let mut resp = Body::from_stream(stream).into_response();
            *resp.status_mut() = StatusCode::PARTIAL_CONTENT;
            insert_header(&mut resp, header::CONTENT_TYPE, &mime);
            insert_header(&mut resp, header::ACCEPT_RANGES, "bytes");
            insert_header(
                &mut resp,
                header::CONTENT_RANGE,
                &format!("bytes {start}-{end}/{total_len}"),
            );
            insert_header(&mut resp, header::CONTENT_LENGTH, &chunk_len.to_string());
            insert_header(&mut resp, header::CACHE_CONTROL, "private, max-age=300");
            return Ok(resp);
        }

        let stream = ReaderStream::new(file);
        let mut resp = Body::from_stream(stream).into_response();
        *resp.status_mut() = StatusCode::OK;
        insert_header(&mut resp, header::CONTENT_TYPE, &mime);
        insert_header(&mut resp, header::ACCEPT_RANGES, "bytes");
        insert_header(&mut resp, header::CONTENT_LENGTH, &total_len.to_string());
        insert_header(&mut resp, header::CACHE_CONTROL, "private, max-age=300");
        return Ok(resp);
    }

    let (stream, len, mime) = state.store.open_media_stream(&storage_path).await?;
    let mut resp = Body::from_stream(stream).into_response();
    *resp.status_mut() = StatusCode::OK;
    insert_header(&mut resp, header::CONTENT_TYPE, &mime);
    if let Some(l) = len {
        insert_header(&mut resp, header::CONTENT_LENGTH, &l.to_string());
    }
    insert_header(&mut resp, header::CACHE_CONTROL, "private, max-age=300");
    Ok(resp)
}

fn insert_header(resp: &mut Response, name: header::HeaderName, value: &str) {
    if let Ok(val) = HeaderValue::from_str(value) {
        resp.headers_mut().insert(name, val);
    }
}

fn parse_byte_range(header_val: &str, total: u64) -> Option<(u64, u64)> {
    if total == 0 {
        return None;
    }
    let spec = header_val.strip_prefix("bytes=")?;
    let (start_str, end_str) = spec.split_once('-')?;
    if start_str.is_empty() {
        let suffix: u64 = end_str.parse().ok()?;
        let start = total.saturating_sub(suffix);
        return Some((start, total - 1));
    }
    let start: u64 = start_str.parse().ok()?;
    if start >= total {
        return None;
    }
    let end = if end_str.is_empty() {
        total - 1
    } else {
        end_str.parse::<u64>().ok()?.min(total - 1)
    };
    if end < start {
        return None;
    }
    Some((start, end))
}

fn guess_mime(path: &str) -> String {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".wav") {
        "audio/wav"
    } else if lower.ends_with(".webm") {
        "video/webm"
    } else if lower.ends_with(".mp4") {
        "video/mp4"
    } else if lower.ends_with(".m4a") {
        "audio/mp4"
    } else if lower.ends_with(".ogg") {
        "audio/ogg"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else {
        "application/octet-stream"
    }
    .to_string()
}
