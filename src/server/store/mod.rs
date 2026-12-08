pub mod local;
pub mod supabase;

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use bytes::Bytes;
use chrono::{DateTime, Utc};
use futures::Stream;
use uuid::Uuid;

use crate::shared::models::{
    ApiErrorBody, BulkMessageRequest, DashboardStats, Guest, GuestCreateRequest, GuestPatchRequest,
    Message, MessageListResponse, MessagePatchRequest, MessageQuery, MyMessagePatchRequest,
    WeddingConfig, WeddingConfigPatchRequest, ZipScope,
};

#[derive(Debug, Clone)]
pub struct SignedUploadTarget {
    pub signed_upload_url: String,
    pub tus_endpoint: Option<String>,
    pub tus_token: Option<String>,
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
pub type MediaByteStream = Pin<Box<dyn Stream<Item = Result<Bytes, AppError>> + Send>>;

#[derive(Debug)]
pub enum AppError {
    Unauthorized(String),
    TooManyRequests {
        message: String,
        retry_after_seconds: i64,
    },
    BadRequest(String),
    NotFound(String),
    Internal(String),
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AppError::Unauthorized(m)
            | AppError::BadRequest(m)
            | AppError::NotFound(m)
            | AppError::Internal(m) => write!(f, "{m}"),
            AppError::TooManyRequests { message, .. } => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for AppError {}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        match self {
            AppError::Unauthorized(msg) => (
                StatusCode::UNAUTHORIZED,
                Json(ApiErrorBody {
                    error: msg,
                    retry_after_seconds: None,
                }),
            )
                .into_response(),
            AppError::TooManyRequests {
                message,
                retry_after_seconds,
            } => (
                StatusCode::TOO_MANY_REQUESTS,
                Json(ApiErrorBody {
                    error: message,
                    retry_after_seconds: Some(retry_after_seconds),
                }),
            )
                .into_response(),
            AppError::BadRequest(msg) => (
                StatusCode::BAD_REQUEST,
                Json(ApiErrorBody {
                    error: msg,
                    retry_after_seconds: None,
                }),
            )
                .into_response(),
            AppError::NotFound(msg) => (
                StatusCode::NOT_FOUND,
                Json(ApiErrorBody {
                    error: msg,
                    retry_after_seconds: None,
                }),
            )
                .into_response(),
            AppError::Internal(msg) => {
                eprintln!("[erreur serveur] {msg}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ApiErrorBody {
                        error: "Une erreur est survenue côté serveur. Merci de réessayer.".to_string(),
                        retry_after_seconds: None,
                    }),
                )
                    .into_response()
            }
        }
    }
}

pub trait DataStore: Send + Sync {
    fn get_setting<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<String>, AppError>>;

    fn set_setting<'a>(
        &'a self,
        key: &'a str,
        value: &'a str,
    ) -> BoxFuture<'a, Result<(), AppError>>;

    fn count_recent_failed_attempts<'a>(
        &'a self,
        ip: &'a str,
        since: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<(usize, Option<DateTime<Utc>>), AppError>>;

    fn record_login_attempt<'a>(
        &'a self,
        ip: &'a str,
        success: bool,
    ) -> BoxFuture<'a, Result<(), AppError>>;

    fn get_config(&self) -> BoxFuture<'_, Result<WeddingConfig, AppError>>;

    fn patch_config(
        &self,
        patch: WeddingConfigPatchRequest,
    ) -> BoxFuture<'_, Result<WeddingConfig, AppError>>;

    fn set_cover_image<'a>(
        &'a self,
        storage_path: &'a str,
        bytes: Bytes,
        mime: &'a str,
    ) -> BoxFuture<'a, Result<WeddingConfig, AppError>>;

    fn get_dashboard_stats(&self) -> BoxFuture<'_, Result<DashboardStats, AppError>>;

    fn list_messages(&self, query: MessageQuery) -> BoxFuture<'_, Result<MessageListResponse, AppError>>;

    fn list_messages_for_zip<'a>(
        &'a self,
        scope: ZipScope,
        ids: &'a [Uuid],
        audio_only: bool,
    ) -> BoxFuture<'a, Result<Vec<Message>, AppError>>;

    fn get_message(&self, id: Uuid) -> BoxFuture<'_, Result<Option<Message>, AppError>>;

    fn patch_message(
        &self,
        id: Uuid,
        patch: MessagePatchRequest,
    ) -> BoxFuture<'_, Result<Message, AppError>>;

    fn bulk_messages(&self, req: BulkMessageRequest) -> BoxFuture<'_, Result<usize, AppError>>;

    fn delete_message_permanently(&self, id: Uuid) -> BoxFuture<'_, Result<(), AppError>>;

    fn list_guests(&self) -> BoxFuture<'_, Result<Vec<Guest>, AppError>>;

    fn get_guest(&self, id: Uuid) -> BoxFuture<'_, Result<Option<Guest>, AppError>>;

    fn create_guest(
        &self,
        req: GuestCreateRequest,
        slug: String,
    ) -> BoxFuture<'_, Result<Guest, AppError>>;

    fn patch_guest(&self, id: Uuid, req: GuestPatchRequest)
        -> BoxFuture<'_, Result<Guest, AppError>>;

    fn import_guests(
        &self,
        rows: Vec<(String, Option<String>, Option<String>, String)>,
    ) -> BoxFuture<'_, Result<(Vec<Guest>, usize), AppError>>;

    fn create_signed_media_url<'a>(
        &'a self,
        storage_path: &'a str,
        expires_in_secs: i64,
    ) -> BoxFuture<'a, Result<String, AppError>>;

    fn open_media_stream<'a>(
        &'a self,
        storage_path: &'a str,
    ) -> BoxFuture<'a, Result<(MediaByteStream, Option<u64>, String), AppError>>;

    fn log_download<'a>(
        &'a self,
        kind: &'a str,
        ids: &'a [Uuid],
        audio_only: bool,
        item_count: usize,
    ) -> BoxFuture<'a, Result<(), AppError>>;

    fn upload_object<'a>(
        &'a self,
        storage_path: &'a str,
        bytes: Bytes,
        mime: &'a str,
    ) -> BoxFuture<'a, Result<(), AppError>>;

    fn seed_data(
        &self,
        config: WeddingConfig,
        guests: Vec<Guest>,
        messages: Vec<Message>,
        pin_hash: Option<String>,
    ) -> BoxFuture<'_, Result<(), AppError>>;

    fn read_local_object_path(&self, _storage_path: &str) -> Option<PathBuf> {
        None
    }

    // ---- Méthodes de l'Espace Invité ----

    fn record_link_open<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, Result<i64, AppError>>;

    fn find_guest_by_slug<'a>(&'a self, slug: &'a str) -> BoxFuture<'a, Result<Option<Guest>, AppError>>;

    fn create_pending_message(
        &self,
        msg: Message,
        edit_token_hash: String,
        client_ip_hash: String,
        user_agent: String,
    ) -> BoxFuture<'_, Result<Message, AppError>>;

    fn create_signed_upload_target<'a>(
        &'a self,
        storage_path: &'a str,
    ) -> BoxFuture<'a, Result<SignedUploadTarget, AppError>>;

    fn verify_uploaded_object<'a>(
        &'a self,
        storage_path: &'a str,
    ) -> BoxFuture<'a, Result<Option<(u64, Option<String>)>, AppError>>;

    fn complete_pending_message<'a>(
        &'a self,
        id: Uuid,
        edit_token_hash: &'a str,
        actual_size: i64,
        duration_seconds: i32,
        waveform_peaks: Option<Vec<f32>>,
        replace_id: Option<Uuid>,
        guest_slug: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Message, AppError>>;

    fn list_messages_by_edit_token<'a>(
        &'a self,
        edit_token_hash: &'a str,
    ) -> BoxFuture<'a, Result<Vec<Message>, AppError>>;

    fn count_active_messages_by_edit_token<'a>(
        &'a self,
        edit_token_hash: &'a str,
    ) -> BoxFuture<'a, Result<usize, AppError>>;

    fn patch_message_by_edit_token<'a>(
        &'a self,
        id: Uuid,
        edit_token_hash: &'a str,
        patch: MyMessagePatchRequest,
    ) -> BoxFuture<'a, Result<Message, AppError>>;

    fn delete_message_by_edit_token<'a>(
        &'a self,
        id: Uuid,
        edit_token_hash: &'a str,
    ) -> BoxFuture<'a, Result<(), AppError>>;

    fn create_public_signed_media_url<'a>(
        &'a self,
        storage_path: &'a str,
        expires_in_secs: i64,
    ) -> BoxFuture<'a, Result<String, AppError>>;
}
