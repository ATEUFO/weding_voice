use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use bytes::Bytes;
use chrono::{DateTime, NaiveDate, Utc};
use futures::TryStreamExt;
use serde::{Deserialize, Serialize};
use tokio::fs;
use tokio::sync::RwLock;
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use crate::server::auth::sign_media_token;
use crate::server::store::{AppError, BoxFuture, DataStore, MediaByteStream, SignedUploadTarget};
use crate::shared::models::{
    default_suggested_themes, BulkActionKind, BulkMessageRequest, DashboardStats, DownloadLogEntry,
    Guest, GuestCreateRequest, GuestPatchRequest, GuestStatus, MediaType, Message,
    MessageListResponse, MessagePatchRequest, MessageQuery, MessageSort, MessageStatus,
    MyMessagePatchRequest, ThemeOverrides, WeddingConfig, WeddingConfigPatchRequest, ZipScope,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct LoginAttemptRecord {
    ip: String,
    attempted_at: DateTime<Utc>,
    success: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct LocalDb {
    config: WeddingConfig,
    guests: Vec<Guest>,
    messages: Vec<Message>,
    settings: HashMap<String, String>,
    login_attempts: Vec<LoginAttemptRecord>,
    downloads: Vec<DownloadLogEntry>,
    #[serde(default)]
    message_edit_tokens: HashMap<Uuid, String>,
    #[serde(default)]
    link_opens: HashSet<String>,
}

impl Default for LocalDb {
    fn default() -> Self {
        let now = Utc::now();
        Self {
            config: WeddingConfig {
                id: Uuid::new_v4(),
                partner_one: "Amir".to_string(),
                partner_two: "Leslie".to_string(),
                wedding_date: DateTime::parse_from_rfc3339("2027-06-19T15:00:00Z")
                    .map(|d| d.with_timezone(&Utc))
                    .unwrap_or(now),
                cover_image_url: None,
                cover_signed_url: None,
                welcome_message: "Vos proches ont des choses à vous dire".to_string(),
                opens_at: None,
                closes_at: None,
                max_duration_seconds: 120,
                surprise_until: None,
                theme_overrides: ThemeOverrides::default(),
                suggested_themes: default_suggested_themes(),
                max_messages_per_guest: 2,
                public_slug: "amir-et-leslie".to_string(),
                link_opens_count: 0,
                created_at: now,
                updated_at: now,
            },
            guests: Vec::new(),
            messages: Vec::new(),
            settings: HashMap::new(),
            login_attempts: Vec::new(),
            downloads: Vec::new(),
            message_edit_tokens: HashMap::new(),
            link_opens: HashSet::new(),
        }
    }
}

pub struct LocalDemoStore {
    root_dir: PathBuf,
    db_path: PathBuf,
    storage_dir: PathBuf,
    session_secret: String,
    db: RwLock<LocalDb>,
}

impl LocalDemoStore {
    pub fn new(root_dir: PathBuf, session_secret: String) -> Result<Self, AppError> {
        std::fs::create_dir_all(&root_dir)
            .map_err(|e| AppError::Internal(format!("Création dossier démo : {e}")))?;
        let storage_dir = root_dir.join("storage").join("voeux");
        std::fs::create_dir_all(&storage_dir)
            .map_err(|e| AppError::Internal(format!("Création dossier stockage : {e}")))?;

        let db_path = root_dir.join("db.json");
        let db = if db_path.exists() {
            let raw = std::fs::read_to_string(&db_path)
                .map_err(|e| AppError::Internal(format!("Lecture db.json : {e}")))?;
            serde_json::from_str::<LocalDb>(&raw).unwrap_or_default()
        } else {
            let initial = LocalDb::default();
            let serialized = serde_json::to_string_pretty(&initial)
                .map_err(|e| AppError::Internal(format!("Sérialisation db.json : {e}")))?;
            std::fs::write(&db_path, serialized)
                .map_err(|e| AppError::Internal(format!("Écriture db.json : {e}")))?;
            initial
        };

        Ok(Self {
            root_dir,
            db_path,
            storage_dir,
            session_secret,
            db: RwLock::new(db),
        })
    }

    async fn save_db(&self, db: &LocalDb) -> Result<(), AppError> {
        let _ = &self.root_dir;
        let data = serde_json::to_vec_pretty(db)
            .map_err(|e| AppError::Internal(format!("Sérialisation db.json : {e}")))?;
        let tmp_path = self.db_path.with_extension("json.tmp");
        fs::write(&tmp_path, data)
            .await
            .map_err(|e| AppError::Internal(format!("Écriture temporaire db.json : {e}")))?;
        fs::rename(&tmp_path, &self.db_path)
            .await
            .map_err(|e| AppError::Internal(format!("Remplacement db.json : {e}")))?;
        Ok(())
    }

    fn safe_object_path(&self, storage_path: &str) -> Result<PathBuf, AppError> {
        let rel = Path::new(storage_path);
        for comp in rel.components() {
            match comp {
                Component::Normal(_) => {}
                _ => {
                    return Err(AppError::BadRequest(
                        "Chemin de fichier non autorisé.".to_string(),
                    ))
                }
            }
        }
        Ok(self.storage_dir.join(rel))
    }

    fn attach_cover_url(&self, mut config: WeddingConfig) -> WeddingConfig {
        if let Some(ref path) = config.cover_image_url {
            if path.starts_with("http://") || path.starts_with("https://") || path.starts_with('/') {
                config.cover_signed_url = Some(path.clone());
            } else if let Ok(token) = sign_media_token(path, &self.session_secret, 600) {
                config.cover_signed_url = Some(format!("/api/admin/media/{token}"));
            }
        } else {
            config.cover_signed_url = None;
        }
        config
    }
}

fn mime_from_path(path: &str) -> String {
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

fn filter_and_sort_messages(messages: &[Message], query: &MessageQuery) -> (Vec<Message>, Vec<String>) {
    let target_status = query.status.unwrap_or(MessageStatus::Active);
    let mut tags_set = BTreeSet::new();
    for m in messages.iter().filter(|m| m.status == MessageStatus::Active) {
        for t in &m.tags {
            let trimmed = t.trim();
            if !trimmed.is_empty() {
                tags_set.insert(trimmed.to_string());
            }
        }
    }

    let search_q = query
        .search
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let tag_filter = query
        .tag
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let date_from = query
        .date_from
        .as_deref()
        .and_then(|s| NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok());
    let date_to = query
        .date_to
        .as_deref()
        .and_then(|s| NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok());

    let mut filtered: Vec<Message> = messages
        .iter()
        .filter(|m| m.status == target_status)
        .filter(|m| {
            if let Some(ref q) = search_q {
                let in_name = m.guest_name.to_ascii_lowercase().contains(q);
                let in_note = m.private_note.to_ascii_lowercase().contains(q);
                let in_tags = m.tags.iter().any(|t| t.to_ascii_lowercase().contains(q));
                in_name || in_note || in_tags
            } else {
                true
            }
        })
        .filter(|m| match query.filter.as_deref() {
            Some("unlistened") => !m.listened,
            Some("favorites") => m.is_favorite,
            Some("audio") => m.media_type == MediaType::Audio,
            Some("video") => m.media_type == MediaType::Video,
            _ => true,
        })
        .filter(|m| {
            if let Some(ref tf) = tag_filter {
                m.tags.iter().any(|t| t.to_ascii_lowercase() == *tf)
            } else {
                true
            }
        })
        .filter(|m| {
            let msg_date = m.created_at.date_naive();
            if let Some(from) = date_from
                && msg_date < from
            {
                return false;
            }
            if let Some(to) = date_to
                && msg_date > to
            {
                return false;
            }
            true
        })
        .cloned()
        .collect();

    let sort = query.sort.unwrap_or_default();
    match sort {
        MessageSort::Newest => filtered.sort_by(|a, b| b.created_at.cmp(&a.created_at)),
        MessageSort::Oldest => filtered.sort_by(|a, b| a.created_at.cmp(&b.created_at)),
        MessageSort::Longest => filtered.sort_by(|a, b| {
            b.duration_seconds
                .cmp(&a.duration_seconds)
                .then_with(|| b.created_at.cmp(&a.created_at))
        }),
        MessageSort::Shortest => filtered.sort_by(|a, b| {
            a.duration_seconds
                .cmp(&b.duration_seconds)
                .then_with(|| b.created_at.cmp(&a.created_at))
        }),
        MessageSort::Alphabetical => filtered.sort_by(|a, b| {
            a.guest_name
                .to_ascii_lowercase()
                .cmp(&b.guest_name.to_ascii_lowercase())
        }),
    }

    (filtered, tags_set.into_iter().collect())
}

impl DataStore for LocalDemoStore {
    fn get_setting<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<String>, AppError>> {
        Box::pin(async move {
            let db = self.db.read().await;
            Ok(db.settings.get(key).cloned())
        })
    }

    fn set_setting<'a>(
        &'a self,
        key: &'a str,
        value: &'a str,
    ) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            let mut db = self.db.write().await;
            db.settings.insert(key.to_string(), value.to_string());
            self.save_db(&db).await
        })
    }

    fn count_recent_failed_attempts<'a>(
        &'a self,
        ip: &'a str,
        since: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<(usize, Option<DateTime<Utc>>), AppError>> {
        Box::pin(async move {
            let db = self.db.read().await;
            // On ne bloque que sur les échecs consécutifs récents depuis le dernier succès éventuel
            let last_success = db
                .login_attempts
                .iter()
                .filter(|a| a.ip == ip && a.success && a.attempted_at >= since)
                .map(|a| a.attempted_at)
                .max();
            let cutoff = last_success.map(|d| d.max(since)).unwrap_or(since);

            let recent: Vec<DateTime<Utc>> = db
                .login_attempts
                .iter()
                .filter(|a| a.ip == ip && !a.success && a.attempted_at >= cutoff)
                .map(|a| a.attempted_at)
                .collect();
            let oldest = recent.iter().min().copied();
            Ok((recent.len(), oldest))
        })
    }

    fn record_login_attempt<'a>(
        &'a self,
        ip: &'a str,
        success: bool,
    ) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            let mut db = self.db.write().await;
            db.login_attempts.push(LoginAttemptRecord {
                ip: ip.to_string(),
                attempted_at: Utc::now(),
                success,
            });
            // Conserver les 500 dernières tentatives au maximum
            if db.login_attempts.len() > 500 {
                let excess = db.login_attempts.len() - 500;
                db.login_attempts.drain(0..excess);
            }
            self.save_db(&db).await
        })
    }

    fn get_config(&self) -> BoxFuture<'_, Result<WeddingConfig, AppError>> {
        Box::pin(async move {
            let db = self.db.read().await;
            Ok(self.attach_cover_url(db.config.clone()))
        })
    }

    fn patch_config(
        &self,
        patch: WeddingConfigPatchRequest,
    ) -> BoxFuture<'_, Result<WeddingConfig, AppError>> {
        Box::pin(async move {
            let mut db = self.db.write().await;
            if let Some(v) = patch.partner_one {
                let t = v.trim().to_string();
                if !t.is_empty() {
                    db.config.partner_one = t;
                }
            }
            if let Some(v) = patch.partner_two {
                let t = v.trim().to_string();
                if !t.is_empty() {
                    db.config.partner_two = t;
                }
            }
            if let Some(v) = patch.wedding_date {
                db.config.wedding_date = v;
            }
            if let Some(v) = patch.welcome_message {
                db.config.welcome_message = v.trim().to_string();
            }
            if let Some(v) = patch.opens_at {
                db.config.opens_at = v;
            }
            if let Some(v) = patch.closes_at {
                db.config.closes_at = v;
            }
            if let Some(v) = patch.max_duration_seconds {
                db.config.max_duration_seconds = v.clamp(15, 600);
            }
            if let Some(v) = patch.surprise_until {
                db.config.surprise_until = v;
            }
            if let Some(v) = patch.theme_overrides {
                db.config.theme_overrides = v;
            }
            if let Some(v) = patch.suggested_themes {
                db.config.suggested_themes = v;
            }
            if let Some(v) = patch.max_messages_per_guest {
                db.config.max_messages_per_guest = v.clamp(1, 10);
            }
            if let Some(v) = patch.public_slug {
                let s = crate::shared::format::slugify_ascii(&v).to_ascii_lowercase();
                if !s.is_empty() {
                    db.config.public_slug = s;
                }
            }
            db.config.updated_at = Utc::now();
            let updated = self.attach_cover_url(db.config.clone());
            self.save_db(&db).await?;
            Ok(updated)
        })
    }

    fn set_cover_image<'a>(
        &'a self,
        storage_path: &'a str,
        bytes: Bytes,
        mime: &'a str,
    ) -> BoxFuture<'a, Result<WeddingConfig, AppError>> {
        Box::pin(async move {
            self.upload_object(storage_path, bytes, mime).await?;
            let mut db = self.db.write().await;
            db.config.cover_image_url = Some(storage_path.to_string());
            db.config.updated_at = Utc::now();
            let updated = self.attach_cover_url(db.config.clone());
            self.save_db(&db).await?;
            Ok(updated)
        })
    }

    fn get_dashboard_stats(&self) -> BoxFuture<'_, Result<DashboardStats, AppError>> {
        Box::pin(async move {
            let db = self.db.read().await;
            let active: Vec<&Message> = db
                .messages
                .iter()
                .filter(|m| m.status == MessageStatus::Active)
                .collect();
            let trashed_count = db
                .messages
                .iter()
                .filter(|m| m.status == MessageStatus::Trashed)
                .count() as i64;
            let total_messages = active.len() as i64;
            let total_duration_seconds: i64 =
                active.iter().map(|m| m.duration_seconds as i64).sum();
            let unlistened_count = active.iter().filter(|m| !m.listened).count() as i64;
            let favorite_count = active.iter().filter(|m| m.is_favorite).count() as i64;
            let audio_count = active
                .iter()
                .filter(|m| m.media_type == MediaType::Audio)
                .count() as i64;
            let video_count = active
                .iter()
                .filter(|m| m.media_type == MediaType::Video)
                .count() as i64;

            let guests_total = db.guests.len() as i64;
            let guests_responded = db
                .guests
                .iter()
                .filter(|g| g.status == GuestStatus::Recorded)
                .count() as i64;

            let mut recent: Vec<Message> = active.into_iter().cloned().collect();
            recent.sort_by(|a, b| b.created_at.cmp(&a.created_at));
            recent.truncate(5);

            Ok(DashboardStats {
                total_messages,
                total_duration_seconds,
                unlistened_count,
                favorite_count,
                audio_count,
                video_count,
                trashed_count,
                guests_total,
                guests_responded,
                link_opens_count: db.config.link_opens_count,
                recent_messages: recent,
            })
        })
    }

    fn list_messages(&self, query: MessageQuery) -> BoxFuture<'_, Result<MessageListResponse, AppError>> {
        Box::pin(async move {
            let db = self.db.read().await;
            let (filtered, available_tags) = filter_and_sort_messages(&db.messages, &query);
            let total = filtered.len();
            let page = query.page.unwrap_or(1).max(1);
            let per_page = query.per_page.unwrap_or(30).clamp(1, 200);
            let start = (page - 1) * per_page;
            let items: Vec<Message> = if start >= total {
                Vec::new()
            } else {
                let end = (start + per_page).min(total);
                filtered[start..end].to_vec()
            };
            let has_more = start + items.len() < total;
            Ok(MessageListResponse {
                items,
                total,
                page,
                per_page,
                has_more,
                available_tags,
            })
        })
    }

    fn list_messages_for_zip<'a>(
        &'a self,
        scope: ZipScope,
        ids: &'a [Uuid],
        audio_only: bool,
    ) -> BoxFuture<'a, Result<Vec<Message>, AppError>> {
        Box::pin(async move {
            let db = self.db.read().await;
            let mut items: Vec<Message> = db
                .messages
                .iter()
                .filter(|m| m.status == MessageStatus::Active)
                .filter(|m| match scope {
                    ZipScope::All => true,
                    ZipScope::Favorites => m.is_favorite,
                    ZipScope::Selection => ids.contains(&m.id),
                })
                .filter(|m| !audio_only || m.media_type == MediaType::Audio)
                .cloned()
                .collect();
            items.sort_by(|a, b| a.created_at.cmp(&b.created_at));
            Ok(items)
        })
    }

    fn get_message(&self, id: Uuid) -> BoxFuture<'_, Result<Option<Message>, AppError>> {
        Box::pin(async move {
            let db = self.db.read().await;
            Ok(db.messages.iter().find(|m| m.id == id).cloned())
        })
    }

    fn patch_message(
        &self,
        id: Uuid,
        patch: MessagePatchRequest,
    ) -> BoxFuture<'_, Result<Message, AppError>> {
        Box::pin(async move {
            let mut db = self.db.write().await;
            let msg = db
                .messages
                .iter_mut()
                .find(|m| m.id == id)
                .ok_or_else(|| AppError::NotFound("Message introuvable.".to_string()))?;

            if let Some(fav) = patch.is_favorite {
                msg.is_favorite = fav;
            }
            if let Some(tags) = patch.tags {
                let mut clean: Vec<String> = Vec::new();
                for t in tags {
                    let trimmed = t.trim().to_string();
                    if !trimmed.is_empty() && !clean.contains(&trimmed) {
                        clean.push(trimmed);
                    }
                }
                msg.tags = clean;
            }
            if let Some(note) = patch.private_note {
                msg.private_note = note;
            }
            if let Some(listened) = patch.listened {
                msg.listened = listened;
            }
            if let Some(status) = patch.status {
                msg.status = status;
                msg.trashed_at = match status {
                    MessageStatus::Trashed => Some(Utc::now()),
                    MessageStatus::Active | MessageStatus::Pending => None,
                };
            }
            msg.updated_at = Utc::now();
            let updated = msg.clone();
            self.save_db(&db).await?;
            Ok(updated)
        })
    }

    fn bulk_messages(&self, req: BulkMessageRequest) -> BoxFuture<'_, Result<usize, AppError>> {
        Box::pin(async move {
            let mut db = self.db.write().await;
            let mut count = 0usize;
            let now = Utc::now();
            let clean_tag = req
                .tag
                .as_deref()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());

            for msg in db.messages.iter_mut() {
                if !req.ids.contains(&msg.id) {
                    continue;
                }
                match req.action {
                    BulkActionKind::Favorite => msg.is_favorite = true,
                    BulkActionKind::Unfavorite => msg.is_favorite = false,
                    BulkActionKind::AddTag => {
                        if let Some(ref tag) = clean_tag
                            && !msg.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
                        {
                            msg.tags.push(tag.clone());
                        }
                    }
                    BulkActionKind::Trash => {
                        msg.status = MessageStatus::Trashed;
                        msg.trashed_at = Some(now);
                    }
                    BulkActionKind::Restore => {
                        msg.status = MessageStatus::Active;
                        msg.trashed_at = None;
                    }
                }
                msg.updated_at = now;
                count += 1;
            }
            self.save_db(&db).await?;
            Ok(count)
        })
    }

    fn delete_message_permanently(&self, id: Uuid) -> BoxFuture<'_, Result<(), AppError>> {
        Box::pin(async move {
            let mut db = self.db.write().await;
            let idx = db
                .messages
                .iter()
                .position(|m| m.id == id)
                .ok_or_else(|| AppError::NotFound("Message introuvable.".to_string()))?;
            let removed = db.messages.remove(idx);
            self.save_db(&db).await?;

            if let Ok(path) = self.safe_object_path(&removed.storage_path)
                && path.exists()
            {
                let _ = fs::remove_file(path).await;
            }
            if let Some(ref norm) = removed.normalized_path
                && let Ok(path) = self.safe_object_path(norm)
                && path.exists()
            {
                let _ = fs::remove_file(path).await;
            }
            Ok(())
        })
    }

    fn list_guests(&self) -> BoxFuture<'_, Result<Vec<Guest>, AppError>> {
        Box::pin(async move {
            let db = self.db.read().await;
            let mut guests = db.guests.clone();
            guests.sort_by(|a, b| b.created_at.cmp(&a.created_at));
            Ok(guests)
        })
    }

    fn get_guest(&self, id: Uuid) -> BoxFuture<'_, Result<Option<Guest>, AppError>> {
        Box::pin(async move {
            let db = self.db.read().await;
            Ok(db.guests.iter().find(|g| g.id == id).cloned())
        })
    }

    fn create_guest(
        &self,
        req: GuestCreateRequest,
        slug: String,
    ) -> BoxFuture<'_, Result<Guest, AppError>> {
        Box::pin(async move {
            let mut db = self.db.write().await;
            let guest = Guest {
                id: Uuid::new_v4(),
                name: req.name.trim().to_string(),
                slug,
                email: req.email.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                phone: req.phone.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                status: req.status.unwrap_or(GuestStatus::Invited),
                created_at: Utc::now(),
            };
            db.guests.push(guest.clone());
            self.save_db(&db).await?;
            Ok(guest)
        })
    }

    fn patch_guest(
        &self,
        id: Uuid,
        req: GuestPatchRequest,
    ) -> BoxFuture<'_, Result<Guest, AppError>> {
        Box::pin(async move {
            let mut db = self.db.write().await;
            let guest = db
                .guests
                .iter_mut()
                .find(|g| g.id == id)
                .ok_or_else(|| AppError::NotFound("Invité introuvable.".to_string()))?;

            if let Some(name) = req.name {
                let t = name.trim().to_string();
                if !t.is_empty() {
                    guest.name = t;
                }
            }
            if let Some(email) = req.email {
                let t = email.trim().to_string();
                guest.email = if t.is_empty() { None } else { Some(t) };
            }
            if let Some(phone) = req.phone {
                let t = phone.trim().to_string();
                guest.phone = if t.is_empty() { None } else { Some(t) };
            }
            if let Some(status) = req.status {
                guest.status = status;
            }
            let updated = guest.clone();
            self.save_db(&db).await?;
            Ok(updated)
        })
    }

    fn import_guests(
        &self,
        rows: Vec<(String, Option<String>, Option<String>, String)>,
    ) -> BoxFuture<'_, Result<(Vec<Guest>, usize), AppError>> {
        Box::pin(async move {
            let mut db = self.db.write().await;
            let mut inserted = Vec::new();
            let mut skipped = 0usize;
            for (name, email, phone, slug) in rows {
                let duplicate = db.guests.iter().any(|g| {
                    g.name.eq_ignore_ascii_case(&name)
                        || (email.is_some() && g.email.as_deref() == email.as_deref())
                });
                if duplicate {
                    skipped += 1;
                    continue;
                }
                let guest = Guest {
                    id: Uuid::new_v4(),
                    name,
                    slug,
                    email,
                    phone,
                    status: GuestStatus::Invited,
                    created_at: Utc::now(),
                };
                db.guests.push(guest.clone());
                inserted.push(guest);
            }
            self.save_db(&db).await?;
            Ok((inserted, skipped))
        })
    }

    fn create_signed_media_url<'a>(
        &'a self,
        storage_path: &'a str,
        expires_in_secs: i64,
    ) -> BoxFuture<'a, Result<String, AppError>> {
        Box::pin(async move {
            let token = sign_media_token(storage_path, &self.session_secret, expires_in_secs)?;
            Ok(format!("/api/admin/media/{token}"))
        })
    }

    fn open_media_stream<'a>(
        &'a self,
        storage_path: &'a str,
    ) -> BoxFuture<'a, Result<(MediaByteStream, Option<u64>, String), AppError>> {
        Box::pin(async move {
            let full_path = self.safe_object_path(storage_path)?;
            let file = fs::File::open(&full_path)
                .await
                .map_err(|_| AppError::NotFound("Fichier audio/vidéo introuvable.".to_string()))?;
            let size = file.metadata().await.ok().map(|m| m.len());
            let stream = ReaderStream::new(file)
                .map_err(|e| AppError::Internal(format!("Lecture flux média : {e}")));
            let boxed: MediaByteStream = Box::pin(stream);
            Ok((boxed, size, mime_from_path(storage_path)))
        })
    }

    fn log_download<'a>(
        &'a self,
        kind: &'a str,
        ids: &'a [Uuid],
        audio_only: bool,
        item_count: usize,
    ) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            let mut db = self.db.write().await;
            db.downloads.push(DownloadLogEntry {
                id: Uuid::new_v4(),
                kind: kind.to_string(),
                message_ids: ids.to_vec(),
                audio_only,
                item_count: item_count as i32,
                created_at: Utc::now(),
            });
            self.save_db(&db).await
        })
    }

    fn upload_object<'a>(
        &'a self,
        storage_path: &'a str,
        bytes: Bytes,
        _mime: &'a str,
    ) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            let full_path = self.safe_object_path(storage_path)?;
            if let Some(parent) = full_path.parent() {
                fs::create_dir_all(parent)
                    .await
                    .map_err(|e| AppError::Internal(format!("Création sous-dossier : {e}")))?;
            }
            fs::write(&full_path, &bytes)
                .await
                .map_err(|e| AppError::Internal(format!("Écriture objet stockage : {e}")))?;
            Ok(())
        })
    }

    fn seed_data(
        &self,
        config: WeddingConfig,
        guests: Vec<Guest>,
        messages: Vec<Message>,
        pin_hash: Option<String>,
    ) -> BoxFuture<'_, Result<(), AppError>> {
        Box::pin(async move {
            let mut db = self.db.write().await;
            db.config = config;
            db.guests = guests;
            db.messages = messages;
            if let Some(hash) = pin_hash {
                db.settings.insert("pin_hash".to_string(), hash);
            }
            self.save_db(&db).await
        })
    }

    fn read_local_object_path(&self, storage_path: &str) -> Option<PathBuf> {
        self.safe_object_path(storage_path).ok()
    }

    fn record_link_open<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, Result<i64, AppError>> {
        Box::pin(async move {
            let mut db = self.db.write().await;
            if db.link_opens.insert(session_id.to_string()) {
                db.config.link_opens_count += 1;
                if db.link_opens.len() > 10_000 {
                    db.link_opens.clear();
                }
                self.save_db(&db).await?;
            }
            Ok(db.config.link_opens_count)
        })
    }

    fn find_guest_by_slug<'a>(&'a self, slug: &'a str) -> BoxFuture<'a, Result<Option<Guest>, AppError>> {
        Box::pin(async move {
            let db = self.db.read().await;
            Ok(db.guests.iter().find(|g| g.slug == slug).cloned())
        })
    }

    fn create_pending_message(
        &self,
        msg: Message,
        edit_token_hash: String,
        _client_ip_hash: String,
        _user_agent: String,
    ) -> BoxFuture<'_, Result<Message, AppError>> {
        Box::pin(async move {
            let mut db = self.db.write().await;
            db.message_edit_tokens.insert(msg.id, edit_token_hash);
            db.messages.push(msg.clone());
            self.save_db(&db).await?;
            Ok(msg)
        })
    }

    fn create_signed_upload_target<'a>(
        &'a self,
        storage_path: &'a str,
    ) -> BoxFuture<'a, Result<SignedUploadTarget, AppError>> {
        Box::pin(async move {
            let token = sign_media_token(storage_path, &self.session_secret, 1800)?;
            Ok(SignedUploadTarget {
                signed_upload_url: format!("/api/public/upload/local/{token}"),
                tus_endpoint: None,
                tus_token: None,
            })
        })
    }

    fn verify_uploaded_object<'a>(
        &'a self,
        storage_path: &'a str,
    ) -> BoxFuture<'a, Result<Option<(u64, Option<String>)>, AppError>> {
        Box::pin(async move {
            let full_path = self.safe_object_path(storage_path)?;
            match fs::metadata(&full_path).await {
                Ok(meta) => Ok(Some((meta.len(), Some(mime_from_path(storage_path))))),
                Err(_) => Ok(None),
            }
        })
    }

    fn complete_pending_message<'a>(
        &'a self,
        id: Uuid,
        edit_token_hash: &'a str,
        actual_size: i64,
        duration_seconds: i32,
        waveform_peaks: Option<Vec<f32>>,
        replace_id: Option<Uuid>,
        guest_slug: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Message, AppError>> {
        Box::pin(async move {
            let mut db = self.db.write().await;
            let owner_ok = db
                .message_edit_tokens
                .get(&id)
                .map(|h| h == edit_token_hash)
                .unwrap_or(false);
            if !owner_ok {
                return Err(AppError::Unauthorized(
                    "Ce jeton ne permet pas de finaliser ce message.".to_string(),
                ));
            }

            let now = Utc::now();
            let linked_guest_id = guest_slug
                .and_then(|s| db.guests.iter().find(|g| g.slug == s).map(|g| g.id));

            if let Some(gid) = linked_guest_id
                && let Some(guest) = db.guests.iter_mut().find(|g| g.id == gid)
            {
                guest.status = GuestStatus::Recorded;
            }

            if let Some(old_id) = replace_id
                && db
                    .message_edit_tokens
                    .get(&old_id)
                    .map(|h| h == edit_token_hash)
                    .unwrap_or(false)
                && let Some(old_msg) = db.messages.iter_mut().find(|m| m.id == old_id)
            {
                old_msg.status = MessageStatus::Trashed;
                old_msg.trashed_at = Some(now);
                old_msg.replaced_by = Some(id);
                old_msg.updated_at = now;
            }

            let msg = db
                .messages
                .iter_mut()
                .find(|m| m.id == id)
                .ok_or_else(|| AppError::NotFound("Message introuvable.".to_string()))?;

            msg.status = MessageStatus::Active;
            msg.size_bytes = actual_size;
            msg.duration_seconds = duration_seconds.max(1);
            if waveform_peaks.is_some() {
                msg.waveform_peaks = waveform_peaks;
            }
            if msg.guest_id.is_none() {
                msg.guest_id = linked_guest_id;
            }
            msg.updated_at = now;

            let updated = msg.clone();
            self.save_db(&db).await?;
            Ok(updated)
        })
    }

    fn list_messages_by_edit_token<'a>(
        &'a self,
        edit_token_hash: &'a str,
    ) -> BoxFuture<'a, Result<Vec<Message>, AppError>> {
        Box::pin(async move {
            let db = self.db.read().await;
            let mut list: Vec<Message> = db
                .messages
                .iter()
                .filter(|m| {
                    m.status == MessageStatus::Active
                        && db
                            .message_edit_tokens
                            .get(&m.id)
                            .map(|h| h == edit_token_hash)
                            .unwrap_or(false)
                })
                .cloned()
                .collect();
            list.sort_by(|a, b| b.created_at.cmp(&a.created_at));
            Ok(list)
        })
    }

    fn count_active_messages_by_edit_token<'a>(
        &'a self,
        edit_token_hash: &'a str,
    ) -> BoxFuture<'a, Result<usize, AppError>> {
        Box::pin(async move {
            let db = self.db.read().await;
            let count = db
                .messages
                .iter()
                .filter(|m| {
                    m.status == MessageStatus::Active
                        && db
                            .message_edit_tokens
                            .get(&m.id)
                            .map(|h| h == edit_token_hash)
                            .unwrap_or(false)
                })
                .count();
            Ok(count)
        })
    }

    fn patch_message_by_edit_token<'a>(
        &'a self,
        id: Uuid,
        edit_token_hash: &'a str,
        patch: MyMessagePatchRequest,
    ) -> BoxFuture<'a, Result<Message, AppError>> {
        Box::pin(async move {
            let mut db = self.db.write().await;
            let owner_ok = db
                .message_edit_tokens
                .get(&id)
                .map(|h| h == edit_token_hash)
                .unwrap_or(false);
            if !owner_ok {
                return Err(AppError::Unauthorized(
                    "Vous ne pouvez modifier que vos propres messages.".to_string(),
                ));
            }
            let msg = db
                .messages
                .iter_mut()
                .find(|m| m.id == id && m.status == MessageStatus::Active)
                .ok_or_else(|| AppError::NotFound("Message introuvable.".to_string()))?;

            if let Some(name) = patch.guest_name {
                msg.guest_name = name;
            }
            if let Some(rel) = patch.relation {
                let r = rel.trim().to_string();
                msg.relation = if r.is_empty() { None } else { Some(r) };
            }
            msg.updated_at = Utc::now();
            let updated = msg.clone();
            self.save_db(&db).await?;
            Ok(updated)
        })
    }

    fn delete_message_by_edit_token<'a>(
        &'a self,
        id: Uuid,
        edit_token_hash: &'a str,
    ) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            let mut db = self.db.write().await;
            let owner_ok = db
                .message_edit_tokens
                .get(&id)
                .map(|h| h == edit_token_hash)
                .unwrap_or(false);
            if !owner_ok {
                return Err(AppError::Unauthorized(
                    "Vous ne pouvez supprimer que vos propres messages.".to_string(),
                ));
            }
            let idx = db
                .messages
                .iter()
                .position(|m| m.id == id)
                .ok_or_else(|| AppError::NotFound("Message introuvable.".to_string()))?;
            let removed = db.messages.remove(idx);
            db.message_edit_tokens.remove(&id);
            self.save_db(&db).await?;
            if let Ok(path) = self.safe_object_path(&removed.storage_path)
                && path.exists()
            {
                let _ = fs::remove_file(path).await;
            }
            Ok(())
        })
    }

    fn create_public_signed_media_url<'a>(
        &'a self,
        storage_path: &'a str,
        expires_in_secs: i64,
    ) -> BoxFuture<'a, Result<String, AppError>> {
        Box::pin(async move {
            let token = sign_media_token(storage_path, &self.session_secret, expires_in_secs)?;
            Ok(format!("/api/public/media/{token}"))
        })
    }
}
