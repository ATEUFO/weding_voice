use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaType {
    Audio,
    Video,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageStatus {
    Pending,
    Active,
    Trashed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuestStatus {
    Invited,
    LinkSent,
    Opened,
    Recorded,
}

impl GuestStatus {
    pub fn label_fr(&self) -> &'static str {
        match self {
            GuestStatus::Invited => "Invité",
            GuestStatus::LinkSent => "Lien envoyé",
            GuestStatus::Opened => "A ouvert",
            GuestStatus::Recorded => "A enregistré",
        }
    }

    pub fn css_class(&self) -> &'static str {
        match self {
            GuestStatus::Invited => "status-invited",
            GuestStatus::LinkSent => "status-link-sent",
            GuestStatus::Opened => "status-opened",
            GuestStatus::Recorded => "status-recorded",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ThemeOverrides {
    #[serde(default = "default_theme_mode")]
    pub mode: String, // "light" | "dark" | "auto"
    #[serde(default = "default_palette")]
    pub palette: String, // "ivoire-rose" | "sauge-champagne" | "nuit-or"
}

fn default_theme_mode() -> String {
    "auto".to_string()
}

fn default_palette() -> String {
    "ivoire-rose".to_string()
}

impl Default for ThemeOverrides {
    fn default() -> Self {
        Self {
            mode: default_theme_mode(),
            palette: default_palette(),
        }
    }
}

pub fn default_suggested_themes() -> Vec<String> {
    vec![
        "Un souvenir avec eux".to_string(),
        "Un conseil pour leur couple".to_string(),
        "Ce que j'aime chez Amir".to_string(),
        "Ce que j'aime chez Leslie".to_string(),
        "Un vœu pour leur avenir".to_string(),
        "Un message libre".to_string(),
    ]
}

fn default_max_messages_per_guest() -> i32 {
    2
}

fn default_public_slug() -> String {
    "amir-et-leslie".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WeddingConfig {
    pub id: Uuid,
    pub partner_one: String,
    pub partner_two: String,
    pub wedding_date: DateTime<Utc>,
    pub cover_image_url: Option<String>,
    #[serde(default)]
    pub cover_signed_url: Option<String>,
    pub welcome_message: String,
    pub opens_at: Option<DateTime<Utc>>,
    pub closes_at: Option<DateTime<Utc>>,
    pub max_duration_seconds: i32,
    pub surprise_until: Option<DateTime<Utc>>,
    #[serde(default)]
    pub theme_overrides: ThemeOverrides,
    #[serde(default = "default_suggested_themes")]
    pub suggested_themes: Vec<String>,
    #[serde(default = "default_max_messages_per_guest")]
    pub max_messages_per_guest: i32,
    #[serde(default = "default_public_slug")]
    pub public_slug: String,
    #[serde(default)]
    pub link_opens_count: i64,
    pub created_at: DateTime<Utc>,
    #[serde(default = "Utc::now")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Guest {
    pub id: Uuid,
    pub name: String,
    pub slug: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub status: GuestStatus,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Message {
    pub id: Uuid,
    pub guest_id: Option<Uuid>,
    pub guest_name: String,
    pub media_type: MediaType,
    pub storage_path: String,
    pub normalized_path: Option<String>,
    pub original_mime_type: String,
    pub duration_seconds: i32,
    pub size_bytes: i64,
    pub theme_prompt: Option<String>,
    #[serde(default)]
    pub waveform_peaks: Option<Vec<f32>>,
    pub is_favorite: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub private_note: String,
    pub listened: bool,
    pub status: MessageStatus,
    pub trashed_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub relation: Option<String>,
    #[serde(default)]
    pub replaced_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageDetailResponse {
    pub message: Message,
    pub signed_url: String,
    pub guest: Option<Guest>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageListResponse {
    pub items: Vec<Message>,
    pub total: usize,
    pub page: usize,
    pub per_page: usize,
    pub has_more: bool,
    pub available_tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardStats {
    pub total_messages: i64,
    pub total_duration_seconds: i64,
    pub unlistened_count: i64,
    pub favorite_count: i64,
    pub audio_count: i64,
    pub video_count: i64,
    pub trashed_count: i64,
    pub guests_total: i64,
    pub guests_responded: i64,
    #[serde(default)]
    pub link_opens_count: i64,
    pub recent_messages: Vec<Message>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MessageSort {
    #[default]
    Newest,
    Oldest,
    Longest,
    Shortest,
    Alphabetical,
}

impl MessageSort {
    pub fn as_str(&self) -> &'static str {
        match self {
            MessageSort::Newest => "newest",
            MessageSort::Oldest => "oldest",
            MessageSort::Longest => "longest",
            MessageSort::Shortest => "shortest",
            MessageSort::Alphabetical => "alphabetical",
        }
    }

    pub fn from_str_param(s: &str) -> Self {
        match s {
            "oldest" => MessageSort::Oldest,
            "longest" => MessageSort::Longest,
            "shortest" => MessageSort::Shortest,
            "alphabetical" => MessageSort::Alphabetical,
            _ => MessageSort::Newest,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MessageQuery {
    pub status: Option<MessageStatus>,
    pub search: Option<String>,
    pub filter: Option<String>, // "all" | "unlistened" | "favorites" | "audio" | "video"
    pub tag: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub sort: Option<MessageSort>,
    pub page: Option<usize>,
    pub per_page: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessagePatchRequest {
    pub is_favorite: Option<bool>,
    pub tags: Option<Vec<String>>,
    pub private_note: Option<String>,
    pub listened: Option<bool>,
    pub status: Option<MessageStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BulkActionKind {
    Favorite,
    Unfavorite,
    AddTag,
    Trash,
    Restore,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BulkMessageRequest {
    pub ids: Vec<Uuid>,
    pub action: BulkActionKind,
    pub tag: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BulkMessageResponse {
    pub updated_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZipScope {
    Selection,
    Favorites,
    All,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZipDownloadRequest {
    pub scope: ZipScope,
    #[serde(default)]
    pub ids: Vec<Uuid>,
    #[serde(default)]
    pub audio_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginRequest {
    pub pin: String,
    #[serde(default)]
    pub remember_me: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginResponse {
    pub ok: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PinChangeRequest {
    pub current_pin: String,
    pub new_pin: String,
    pub confirm_pin: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenericOkResponse {
    pub ok: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuestCreateRequest {
    pub name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub status: Option<GuestStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuestPatchRequest {
    pub name: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub status: Option<GuestStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuestImportRequest {
    pub csv_content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuestImportResponse {
    pub imported: usize,
    pub skipped: usize,
    pub guests: Vec<Guest>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuestListResponse {
    pub items: Vec<Guest>,
    pub public_app_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeddingConfigPatchRequest {
    pub partner_one: Option<String>,
    pub partner_two: Option<String>,
    pub wedding_date: Option<DateTime<Utc>>,
    pub welcome_message: Option<String>,
    pub opens_at: Option<Option<DateTime<Utc>>>,
    pub closes_at: Option<Option<DateTime<Utc>>>,
    pub max_duration_seconds: Option<i32>,
    pub surprise_until: Option<Option<DateTime<Utc>>>,
    pub theme_overrides: Option<ThemeOverrides>,
    pub suggested_themes: Option<Vec<String>>,
    pub max_messages_per_guest: Option<i32>,
    pub public_slug: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeleteConfirmRequest {
    pub confirmation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiErrorBody {
    pub error: String,
    #[serde(default)]
    pub retry_after_seconds: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadLogEntry {
    pub id: Uuid,
    pub kind: String,
    pub message_ids: Vec<Uuid>,
    pub audio_only: bool,
    pub item_count: i32,
    pub created_at: DateTime<Utc>,
}

// ============================================================================
// DTOs de l'Espace Invité (routes publiques)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CollectionState {
    BeforeOpen,
    Open,
    Closed,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PublicConfigResponse {
    pub partner_one: String,
    pub partner_two: String,
    pub wedding_date: DateTime<Utc>,
    pub has_cover_image: bool,
    pub cover_url: Option<String>,
    pub welcome_message: String,
    pub opens_at: Option<DateTime<Utc>>,
    pub closes_at: Option<DateTime<Utc>>,
    pub collection_state: CollectionState,
    pub max_duration_seconds: i32,
    pub suggested_themes: Vec<String>,
    pub max_messages_per_guest: i32,
    pub max_audio_size_bytes: u64,
    pub max_video_size_bytes: u64,
    pub public_slug: String,
    pub theme_overrides: ThemeOverrides,
    pub turnstile_site_key: Option<String>,
    pub guest_name_hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkOpenRequest {
    pub session_id: String,
    #[serde(default)]
    pub guest_slug: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkOpenResponse {
    pub ok: bool,
    pub link_opens_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UploadInitRequest {
    pub guest_name: String,
    #[serde(default)]
    pub relation: Option<String>,
    pub media_type: MediaType,
    pub original_mime_type: String,
    pub size_bytes: i64,
    pub duration_seconds: i32,
    #[serde(default)]
    pub theme_prompt: Option<String>,
    #[serde(default)]
    pub edit_token: Option<String>,
    #[serde(default)]
    pub replace_message_id: Option<Uuid>,
    #[serde(default)]
    pub guest_slug: Option<String>,
    #[serde(default)]
    pub website: Option<String>, // honeypot invisible
    #[serde(default)]
    pub turnstile_token: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UploadInitResponse {
    pub message_id: Uuid,
    pub edit_token: String,
    pub storage_path: String,
    pub signed_upload_url: String,
    pub tus_endpoint: Option<String>,
    pub tus_token: Option<String>,
    pub chunk_size_bytes: usize,
    pub bucket_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UploadCompleteRequest {
    pub message_id: Uuid,
    pub edit_token: String,
    pub duration_seconds: i32,
    #[serde(default)]
    pub waveform_peaks: Option<Vec<f32>>,
    #[serde(default)]
    pub replace_message_id: Option<Uuid>,
    #[serde(default)]
    pub guest_slug: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UploadCompleteResponse {
    pub message: Message,
    pub signed_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuestMessageItem {
    pub message: Message,
    pub signed_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MyMessagesResponse {
    pub items: Vec<GuestMessageItem>,
    pub max_messages_per_guest: i32,
    pub collection_state: CollectionState,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MyMessagePatchRequest {
    #[serde(default)]
    pub guest_name: Option<String>,
    #[serde(default)]
    pub relation: Option<String>,
}
