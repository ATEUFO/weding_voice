use std::collections::BTreeSet;

use bytes::Bytes;
use chrono::{DateTime, Utc};
use futures::TryStreamExt;
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, CONTENT_TYPE};
use reqwest::Client;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::server::store::{AppError, BoxFuture, DataStore, MediaByteStream, SignedUploadTarget};
use crate::shared::format::percent_encode_component;
use crate::shared::models::{
    BulkActionKind, BulkMessageRequest, DashboardStats, Guest, GuestCreateRequest,
    GuestPatchRequest, GuestStatus, Message, MessageListResponse, MessagePatchRequest,
    MessageQuery, MessageSort, MessageStatus, MyMessagePatchRequest, ThemeOverrides, WeddingConfig,
    WeddingConfigPatchRequest, ZipScope,
};

pub struct SupabaseStore {
    client: Client,
    base_url: String,
    service_key: String,
}

impl SupabaseStore {
    pub fn new(base_url: String, service_key: String) -> Result<Self, AppError> {
        if service_key.starts_with("sb_publishable_") {
            return Err(AppError::BadRequest(
                "SUPABASE_SERVICE_ROLE_KEY contient une clé publique (sb_publishable_...). Utilisez la clé secrète (sb_secret_... ou legacy service_role) depuis Supabase > Project Settings > API Keys.".to_string(),
            ));
        }

        let mut default_headers = HeaderMap::new();
        let api_val = HeaderValue::from_str(&service_key)
            .map_err(|e| AppError::Internal(format!("Clé Supabase invalide : {e}")))?;
        default_headers.insert("apikey", api_val);

        // Supabase rejette les nouvelles clés opaques `sb_secret_...` dans `Authorization: Bearer`
        // (réservé aux JWT comme l'ancienne clé `service_role`).
        let is_legacy_jwt = !service_key.starts_with("sb_") && service_key.split('.').count() == 3;
        if is_legacy_jwt {
            let auth_val = HeaderValue::from_str(&format!("Bearer {service_key}"))
                .map_err(|e| AppError::Internal(format!("Header Authorization invalide : {e}")))?;
            default_headers.insert(AUTHORIZATION, auth_val);
        }

        let client = Client::builder()
            .default_headers(default_headers)
            .build()
            .map_err(|e| AppError::Internal(format!("Client HTTP Supabase : {e}")))?;

        Ok(Self {
            client,
            base_url: base_url.trim_end_matches('/').to_string(),
            service_key,
        })
    }

    fn rest_url(&self, table_or_rpc: &str) -> String {
        format!("{}/rest/v1/{}", self.base_url, table_or_rpc)
    }

    fn storage_url(&self, suffix: &str) -> String {
        format!("{}/storage/v1/{}", self.base_url, suffix.trim_start_matches('/'))
    }

    async fn check_status(resp: reqwest::Response, ctx: &str) -> Result<reqwest::Response, AppError> {
        if resp.status().is_success() {
            Ok(resp)
        } else {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            Err(AppError::Internal(format!(
                "Erreur Supabase ({ctx}) [{status}] : {text}"
            )))
        }
    }

    async fn attach_cover_signed_url(&self, mut config: WeddingConfig) -> WeddingConfig {
        if let Some(ref path) = config.cover_image_url {
            if path.starts_with("http://") || path.starts_with("https://") {
                config.cover_signed_url = Some(path.clone());
            } else if let Ok(url) = self.create_signed_media_url(path, 600).await {
                config.cover_signed_url = Some(url);
            }
        }
        config
    }

    async fn fetch_available_tags(&self) -> Result<Vec<String>, AppError> {
        let url = format!("{}?select=tags&status=eq.active", self.rest_url("messages"));
        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| AppError::Internal(format!("Lecture tags Supabase : {e}")))?;
        let resp = Self::check_status(resp, "tags").await?;
        let rows: Vec<Value> = resp
            .json()
            .await
            .map_err(|e| AppError::Internal(format!("JSON tags Supabase : {e}")))?;
        let mut set = BTreeSet::new();
        for row in rows {
            if let Some(arr) = row.get("tags").and_then(|v| v.as_array()) {
                for t in arr {
                    if let Some(s) = t.as_str() {
                        let trimmed = s.trim();
                        if !trimmed.is_empty() {
                            set.insert(trimmed.to_string());
                        }
                    }
                }
            }
        }
        Ok(set.into_iter().collect())
    }
}

fn parse_total_from_content_range(headers: &HeaderMap) -> Option<usize> {
    let val = headers.get("content-range")?.to_str().ok()?;
    let total_part = val.split('/').nth(1)?;
    total_part.parse::<usize>().ok()
}

fn encode_storage_path(path: &str) -> String {
    path.split('/')
        .map(percent_encode_component)
        .collect::<Vec<_>>()
        .join("/")
}

impl DataStore for SupabaseStore {
    fn get_setting<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<String>, AppError>> {
        Box::pin(async move {
            let url = format!(
                "{}?key=eq.{}&select=value&limit=1",
                self.rest_url("settings"),
                percent_encode_component(key)
            );
            let resp = self
                .client
                .get(&url)
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Lecture setting : {e}")))?;
            let resp = Self::check_status(resp, "get_setting").await?;
            let rows: Vec<Value> = resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON setting : {e}")))?;
            Ok(rows
                .first()
                .and_then(|r| r.get("value"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()))
        })
    }

    fn set_setting<'a>(
        &'a self,
        key: &'a str,
        value: &'a str,
    ) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            let url = format!("{}?on_conflict=key", self.rest_url("settings"));
            let resp = self
                .client
                .post(&url)
                .header("Prefer", "resolution=merge-duplicates,return=minimal")
                .json(&json!({
                    "key": key,
                    "value": value,
                    "updated_at": Utc::now(),
                }))
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Écriture setting : {e}")))?;
            Self::check_status(resp, "set_setting").await?;
            Ok(())
        })
    }

    fn count_recent_failed_attempts<'a>(
        &'a self,
        ip: &'a str,
        since: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<(usize, Option<DateTime<Utc>>), AppError>> {
        Box::pin(async move {
            let url = format!(
                "{}?ip=eq.{}&attempted_at=gte.{}&select=attempted_at,success&order=attempted_at.desc&limit=50",
                self.rest_url("login_attempts"),
                percent_encode_component(ip),
                percent_encode_component(&since.to_rfc3339())
            );
            let resp = self
                .client
                .get(&url)
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Lecture login_attempts : {e}")))?;
            let resp = Self::check_status(resp, "login_attempts").await?;

            #[derive(serde::Deserialize)]
            struct Row {
                attempted_at: DateTime<Utc>,
                success: bool,
            }
            let rows: Vec<Row> = resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON login_attempts : {e}")))?;
            let mut failed_count = 0usize;
            let mut oldest: Option<DateTime<Utc>> = None;
            for row in rows {
                if row.success {
                    break;
                }
                failed_count += 1;
                oldest = Some(match oldest {
                    Some(prev) => prev.min(row.attempted_at),
                    None => row.attempted_at,
                });
            }
            Ok((failed_count, oldest))
        })
    }

    fn record_login_attempt<'a>(
        &'a self,
        ip: &'a str,
        success: bool,
    ) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            let resp = self
                .client
                .post(&self.rest_url("login_attempts"))
                .header("Prefer", "return=minimal")
                .json(&json!({
                    "ip": ip,
                    "success": success,
                    "attempted_at": Utc::now(),
                }))
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Enregistrement tentative : {e}")))?;
            Self::check_status(resp, "record_login_attempt").await?;
            Ok(())
        })
    }

    fn get_config(&self) -> BoxFuture<'_, Result<WeddingConfig, AppError>> {
        Box::pin(async move {
            let url = format!("{}?select=*&limit=1", self.rest_url("wedding_config"));
            let resp = self
                .client
                .get(&url)
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Lecture wedding_config : {e}")))?;
            let resp = Self::check_status(resp, "get_config").await?;
            let mut rows: Vec<WeddingConfig> = resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON wedding_config : {e}")))?;

            if let Some(cfg) = rows.pop() {
                return Ok(self.attach_cover_signed_url(cfg).await);
            }

            // Crée la ligne par défaut si la table est encore vide
            let create_resp = self
                .client
                .post(&self.rest_url("wedding_config"))
                .header("Prefer", "return=representation")
                .json(&json!({
                    "partner_one": "Amir",
                    "partner_two": "Leslie",
                    "welcome_message": "Vos proches ont des choses à vous dire",
                    "max_duration_seconds": 120,
                    "theme_overrides": ThemeOverrides::default(),
                }))
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Initialisation wedding_config : {e}")))?;
            let create_resp = Self::check_status(create_resp, "init_config").await?;
            let mut created: Vec<WeddingConfig> = create_resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON init_config : {e}")))?;
            let cfg = created
                .pop()
                .ok_or_else(|| AppError::Internal("Configuration mariage introuvable.".to_string()))?;
            Ok(self.attach_cover_signed_url(cfg).await)
        })
    }

    fn patch_config(
        &self,
        patch: WeddingConfigPatchRequest,
    ) -> BoxFuture<'_, Result<WeddingConfig, AppError>> {
        Box::pin(async move {
            let current = self.get_config().await?;
            let mut body = serde_json::Map::new();
            if let Some(v) = patch.partner_one {
                body.insert("partner_one".into(), json!(v.trim()));
            }
            if let Some(v) = patch.partner_two {
                body.insert("partner_two".into(), json!(v.trim()));
            }
            if let Some(v) = patch.wedding_date {
                body.insert("wedding_date".into(), json!(v));
            }
            if let Some(v) = patch.welcome_message {
                body.insert("welcome_message".into(), json!(v.trim()));
            }
            if let Some(v) = patch.opens_at {
                body.insert("opens_at".into(), json!(v));
            }
            if let Some(v) = patch.closes_at {
                body.insert("closes_at".into(), json!(v));
            }
            if let Some(v) = patch.max_duration_seconds {
                body.insert("max_duration_seconds".into(), json!(v.clamp(15, 600)));
            }
            if let Some(v) = patch.surprise_until {
                body.insert("surprise_until".into(), json!(v));
            }
            if let Some(v) = patch.theme_overrides {
                body.insert("theme_overrides".into(), json!(v));
            }
            if let Some(v) = patch.suggested_themes {
                body.insert("suggested_themes".into(), json!(v));
            }
            if let Some(v) = patch.max_messages_per_guest {
                body.insert("max_messages_per_guest".into(), json!(v.clamp(1, 10)));
            }
            if let Some(v) = patch.public_slug {
                let s = crate::shared::format::slugify_ascii(&v).to_ascii_lowercase();
                if !s.is_empty() {
                    body.insert("public_slug".into(), json!(s));
                }
            }

            let url = format!("{}?id=eq.{}", self.rest_url("wedding_config"), current.id);
            let resp = self
                .client
                .patch(&url)
                .header("Prefer", "return=representation")
                .json(&Value::Object(body))
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Mise à jour config : {e}")))?;
            let resp = Self::check_status(resp, "patch_config").await?;
            let mut rows: Vec<WeddingConfig> = resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON patch_config : {e}")))?;
            let updated = rows
                .pop()
                .ok_or_else(|| AppError::Internal("Échec de mise à jour de config.".to_string()))?;
            Ok(self.attach_cover_signed_url(updated).await)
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
            let current = self.get_config().await?;
            let url = format!("{}?id=eq.{}", self.rest_url("wedding_config"), current.id);
            let resp = self
                .client
                .patch(&url)
                .header("Prefer", "return=representation")
                .json(&json!({ "cover_image_url": storage_path }))
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Mise à jour cover : {e}")))?;
            let resp = Self::check_status(resp, "set_cover_image").await?;
            let mut rows: Vec<WeddingConfig> = resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON cover : {e}")))?;
            let updated = rows
                .pop()
                .ok_or_else(|| AppError::Internal("Échec mise à jour cover.".to_string()))?;
            Ok(self.attach_cover_signed_url(updated).await)
        })
    }

    fn get_dashboard_stats(&self) -> BoxFuture<'_, Result<DashboardStats, AppError>> {
        Box::pin(async move {
            let url = self.rest_url("rpc/get_admin_dashboard_stats");
            let resp = self
                .client
                .post(&url)
                .json(&json!({}))
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("RPC stats : {e}")))?;
            let resp = Self::check_status(resp, "get_admin_dashboard_stats").await?;
            let stats: DashboardStats = resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON stats : {e}")))?;
            Ok(stats)
        })
    }

    fn list_messages(&self, query: MessageQuery) -> BoxFuture<'_, Result<MessageListResponse, AppError>> {
        Box::pin(async move {
            let status_str = match query.status.unwrap_or(MessageStatus::Active) {
                MessageStatus::Active => "active",
                MessageStatus::Trashed => "trashed",
                MessageStatus::Pending => "pending",
            };
            let mut params = vec![
                ("select".to_string(), "*".to_string()),
                ("status".to_string(), format!("eq.{status_str}")),
            ];

            if let Some(ref search) = query.search {
                let s = search.trim();
                if !s.is_empty() {
                    let esc = s.replace('*', "");
                    params.push((
                        "or".to_string(),
                        format!("(guest_name.ilike.*{esc}*,private_note.ilike.*{esc}*)"),
                    ));
                }
            }

            match query.filter.as_deref() {
                Some("unlistened") => params.push(("listened".to_string(), "eq.false".to_string())),
                Some("favorites") => params.push(("is_favorite".to_string(), "eq.true".to_string())),
                Some("audio") => params.push(("media_type".to_string(), "eq.audio".to_string())),
                Some("video") => params.push(("media_type".to_string(), "eq.video".to_string())),
                _ => {}
            }

            if let Some(ref tag) = query.tag {
                let t = tag.trim();
                if !t.is_empty() {
                    params.push(("tags".to_string(), format!("cs.{{{t}}}")));
                }
            }

            if let Some(ref from) = query.date_from {
                let f = from.trim();
                if !f.is_empty() {
                    params.push(("created_at".to_string(), format!("gte.{f}T00:00:00Z")));
                }
            }
            if let Some(ref to) = query.date_to {
                let t = to.trim();
                if !t.is_empty() {
                    params.push(("created_at".to_string(), format!("lte.{t}T23:59:59Z")));
                }
            }

            let order = match query.sort.unwrap_or_default() {
                MessageSort::Newest => "created_at.desc",
                MessageSort::Oldest => "created_at.asc",
                MessageSort::Longest => "duration_seconds.desc,created_at.desc",
                MessageSort::Shortest => "duration_seconds.asc,created_at.desc",
                MessageSort::Alphabetical => "guest_name.asc",
            };
            params.push(("order".to_string(), order.to_string()));

            let page = query.page.unwrap_or(1).max(1);
            let per_page = query.per_page.unwrap_or(30).clamp(1, 200);
            let offset = (page - 1) * per_page;
            params.push(("limit".to_string(), per_page.to_string()));
            params.push(("offset".to_string(), offset.to_string()));

            let resp = self
                .client
                .get(&self.rest_url("messages"))
                .header("Prefer", "count=exact")
                .query(&params)
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Liste messages : {e}")))?;
            let resp = Self::check_status(resp, "list_messages").await?;
            let total = parse_total_from_content_range(resp.headers()).unwrap_or(0);
            let items: Vec<Message> = resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON messages : {e}")))?;
            let total = total.max(offset + items.len());
            let has_more = offset + items.len() < total;
            let available_tags = self.fetch_available_tags().await.unwrap_or_default();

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
            let mut params = vec![
                ("select".to_string(), "*".to_string()),
                ("status".to_string(), "eq.active".to_string()),
                ("order".to_string(), "created_at.asc".to_string()),
            ];
            match scope {
                ZipScope::All => {}
                ZipScope::Favorites => {
                    params.push(("is_favorite".to_string(), "eq.true".to_string()));
                }
                ZipScope::Selection => {
                    if ids.is_empty() {
                        return Ok(Vec::new());
                    }
                    let joined = ids
                        .iter()
                        .map(|id| id.to_string())
                        .collect::<Vec<_>>()
                        .join(",");
                    params.push(("id".to_string(), format!("in.({joined})")));
                }
            }
            if audio_only {
                params.push(("media_type".to_string(), "eq.audio".to_string()));
            }
            let resp = self
                .client
                .get(&self.rest_url("messages"))
                .query(&params)
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Sélection ZIP : {e}")))?;
            let resp = Self::check_status(resp, "list_messages_for_zip").await?;
            let items: Vec<Message> = resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON ZIP : {e}")))?;
            Ok(items)
        })
    }

    fn get_message(&self, id: Uuid) -> BoxFuture<'_, Result<Option<Message>, AppError>> {
        Box::pin(async move {
            let url = format!("{}?id=eq.{}&select=*&limit=1", self.rest_url("messages"), id);
            let resp = self
                .client
                .get(&url)
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Lecture message : {e}")))?;
            let resp = Self::check_status(resp, "get_message").await?;
            let mut rows: Vec<Message> = resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON message : {e}")))?;
            Ok(rows.pop())
        })
    }

    fn patch_message(
        &self,
        id: Uuid,
        patch: MessagePatchRequest,
    ) -> BoxFuture<'_, Result<Message, AppError>> {
        Box::pin(async move {
            let mut body = serde_json::Map::new();
            if let Some(v) = patch.is_favorite {
                body.insert("is_favorite".into(), json!(v));
            }
            if let Some(tags) = patch.tags {
                let clean: Vec<String> = tags
                    .into_iter()
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty())
                    .collect();
                body.insert("tags".into(), json!(clean));
            }
            if let Some(v) = patch.private_note {
                body.insert("private_note".into(), json!(v));
            }
            if let Some(v) = patch.listened {
                body.insert("listened".into(), json!(v));
            }
            if let Some(status) = patch.status {
                body.insert("status".into(), json!(status));
                let trashed_at = match status {
                    MessageStatus::Trashed => Some(Utc::now()),
                    MessageStatus::Active | MessageStatus::Pending => None,
                };
                body.insert("trashed_at".into(), json!(trashed_at));
            }

            let url = format!("{}?id=eq.{}", self.rest_url("messages"), id);
            let resp = self
                .client
                .patch(&url)
                .header("Prefer", "return=representation")
                .json(&Value::Object(body))
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Mise à jour message : {e}")))?;
            let resp = Self::check_status(resp, "patch_message").await?;
            let mut rows: Vec<Message> = resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON patch_message : {e}")))?;
            rows.pop()
                .ok_or_else(|| AppError::NotFound("Message introuvable.".to_string()))
        })
    }

    fn bulk_messages(&self, req: BulkMessageRequest) -> BoxFuture<'_, Result<usize, AppError>> {
        Box::pin(async move {
            if req.ids.is_empty() {
                return Ok(0);
            }
            let joined = req
                .ids
                .iter()
                .map(|id| id.to_string())
                .collect::<Vec<_>>()
                .join(",");

            if matches!(req.action, BulkActionKind::AddTag) {
                let Some(tag) = req.tag.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
                    return Err(AppError::BadRequest("Le nom du tag est vide.".to_string()));
                };
                let url = format!("{}?id=in.({joined})&select=id,tags", self.rest_url("messages"));
                let resp = self
                    .client
                    .get(&url)
                    .send()
                    .await
                    .map_err(|e| AppError::Internal(format!("Lecture tags lot : {e}")))?;
                let resp = Self::check_status(resp, "bulk_read_tags").await?;
                #[derive(serde::Deserialize)]
                struct Row {
                    id: Uuid,
                    tags: Vec<String>,
                }
                let rows: Vec<Row> = resp
                    .json()
                    .await
                    .map_err(|e| AppError::Internal(format!("JSON tags lot : {e}")))?;
                let mut updated = 0usize;
                for row in rows {
                    let mut tags = row.tags;
                    if !tags.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
                        tags.push(tag.to_string());
                        self.patch_message(
                            row.id,
                            MessagePatchRequest {
                                is_favorite: None,
                                tags: Some(tags),
                                private_note: None,
                                listened: None,
                                status: None,
                            },
                        )
                        .await?;
                    }
                    updated += 1;
                }
                return Ok(updated);
            }

            let now = Utc::now();
            let body = match req.action {
                BulkActionKind::Favorite => json!({ "is_favorite": true }),
                BulkActionKind::Unfavorite => json!({ "is_favorite": false }),
                BulkActionKind::Trash => json!({ "status": "trashed", "trashed_at": now }),
                BulkActionKind::Restore => json!({ "status": "active", "trashed_at": Value::Null }),
                BulkActionKind::AddTag => unreachable!(),
            };

            let url = format!("{}?id=in.({joined})", self.rest_url("messages"));
            let resp = self
                .client
                .patch(&url)
                .header("Prefer", "return=representation")
                .json(&body)
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Action groupée : {e}")))?;
            let resp = Self::check_status(resp, "bulk_messages").await?;
            let rows: Vec<Message> = resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON action groupée : {e}")))?;
            Ok(rows.len())
        })
    }

    fn delete_message_permanently(&self, id: Uuid) -> BoxFuture<'_, Result<(), AppError>> {
        Box::pin(async move {
            let msg = self
                .get_message(id)
                .await?
                .ok_or_else(|| AppError::NotFound("Message introuvable.".to_string()))?;

            let url = format!("{}?id=eq.{}", self.rest_url("messages"), id);
            let resp = self
                .client
                .delete(&url)
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Suppression message : {e}")))?;
            Self::check_status(resp, "delete_message").await?;

            let mut paths = vec![msg.storage_path];
            if let Some(norm) = msg.normalized_path {
                paths.push(norm);
            }
            let del_url = self.storage_url("object/voeux");
            let _ = self
                .client
                .delete(&del_url)
                .json(&json!({ "prefixes": paths }))
                .send()
                .await;
            Ok(())
        })
    }

    fn list_guests(&self) -> BoxFuture<'_, Result<Vec<Guest>, AppError>> {
        Box::pin(async move {
            let url = format!("{}?select=*&order=created_at.desc", self.rest_url("guests"));
            let resp = self
                .client
                .get(&url)
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Liste invités : {e}")))?;
            let resp = Self::check_status(resp, "list_guests").await?;
            let guests: Vec<Guest> = resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON invités : {e}")))?;
            Ok(guests)
        })
    }

    fn get_guest(&self, id: Uuid) -> BoxFuture<'_, Result<Option<Guest>, AppError>> {
        Box::pin(async move {
            let url = format!("{}?id=eq.{}&select=*&limit=1", self.rest_url("guests"), id);
            let resp = self
                .client
                .get(&url)
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Lecture invité : {e}")))?;
            let resp = Self::check_status(resp, "get_guest").await?;
            let mut rows: Vec<Guest> = resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON invité : {e}")))?;
            Ok(rows.pop())
        })
    }

    fn create_guest(
        &self,
        req: GuestCreateRequest,
        slug: String,
    ) -> BoxFuture<'_, Result<Guest, AppError>> {
        Box::pin(async move {
            let resp = self
                .client
                .post(&self.rest_url("guests"))
                .header("Prefer", "return=representation")
                .json(&json!({
                    "name": req.name.trim(),
                    "slug": slug,
                    "email": req.email.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                    "phone": req.phone.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                    "status": req.status.unwrap_or(GuestStatus::Invited),
                }))
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Création invité : {e}")))?;
            let resp = Self::check_status(resp, "create_guest").await?;
            let mut rows: Vec<Guest> = resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON création invité : {e}")))?;
            rows.pop()
                .ok_or_else(|| AppError::Internal("Échec création invité.".to_string()))
        })
    }

    fn patch_guest(
        &self,
        id: Uuid,
        req: GuestPatchRequest,
    ) -> BoxFuture<'_, Result<Guest, AppError>> {
        Box::pin(async move {
            let mut body = serde_json::Map::new();
            if let Some(name) = req.name {
                body.insert("name".into(), json!(name.trim()));
            }
            if let Some(email) = req.email {
                let t = email.trim().to_string();
                body.insert("email".into(), if t.is_empty() { Value::Null } else { json!(t) });
            }
            if let Some(phone) = req.phone {
                let t = phone.trim().to_string();
                body.insert("phone".into(), if t.is_empty() { Value::Null } else { json!(t) });
            }
            if let Some(status) = req.status {
                body.insert("status".into(), json!(status));
            }
            let url = format!("{}?id=eq.{}", self.rest_url("guests"), id);
            let resp = self
                .client
                .patch(&url)
                .header("Prefer", "return=representation")
                .json(&Value::Object(body))
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Mise à jour invité : {e}")))?;
            let resp = Self::check_status(resp, "patch_guest").await?;
            let mut rows: Vec<Guest> = resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON patch_guest : {e}")))?;
            rows.pop()
                .ok_or_else(|| AppError::NotFound("Invité introuvable.".to_string()))
        })
    }

    fn import_guests(
        &self,
        rows: Vec<(String, Option<String>, Option<String>, String)>,
    ) -> BoxFuture<'_, Result<(Vec<Guest>, usize), AppError>> {
        Box::pin(async move {
            let existing = self.list_guests().await?;
            let mut payload = Vec::new();
            let mut skipped = 0usize;

            for (name, email, phone, slug) in rows {
                let dup = existing.iter().any(|g| {
                    g.name.eq_ignore_ascii_case(&name)
                        || (email.is_some() && g.email.as_deref() == email.as_deref())
                });
                if dup {
                    skipped += 1;
                    continue;
                }
                payload.push(json!({
                    "name": name,
                    "slug": slug,
                    "email": email,
                    "phone": phone,
                    "status": "invited",
                }));
            }

            if payload.is_empty() {
                return Ok((Vec::new(), skipped));
            }

            let resp = self
                .client
                .post(&self.rest_url("guests"))
                .header("Prefer", "return=representation")
                .json(&payload)
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Import CSV invités : {e}")))?;
            let resp = Self::check_status(resp, "import_guests").await?;
            let inserted: Vec<Guest> = resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON import invités : {e}")))?;
            Ok((inserted, skipped))
        })
    }

    fn create_signed_media_url<'a>(
        &'a self,
        storage_path: &'a str,
        expires_in_secs: i64,
    ) -> BoxFuture<'a, Result<String, AppError>> {
        Box::pin(async move {
            let encoded = encode_storage_path(storage_path);
            let url = self.storage_url(&format!("object/sign/voeux/{encoded}"));
            let resp = self
                .client
                .post(&url)
                .json(&json!({ "expiresIn": expires_in_secs }))
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Signature URL Storage : {e}")))?;
            let resp = Self::check_status(resp, "create_signed_url").await?;
            #[derive(serde::Deserialize)]
            struct SignResp {
                #[serde(rename = "signedURL")]
                signed_url: String,
            }
            let parsed: SignResp = resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON URL signée : {e}")))?;
            if parsed.signed_url.starts_with("http") {
                Ok(parsed.signed_url)
            } else if parsed.signed_url.starts_with("/storage/v1") {
                Ok(format!("{}{}", self.base_url, parsed.signed_url))
            } else {
                Ok(format!("{}/storage/v1{}", self.base_url, parsed.signed_url))
            }
        })
    }

    fn open_media_stream<'a>(
        &'a self,
        storage_path: &'a str,
    ) -> BoxFuture<'a, Result<(MediaByteStream, Option<u64>, String), AppError>> {
        Box::pin(async move {
            let encoded = encode_storage_path(storage_path);
            let url = self.storage_url(&format!("object/authenticated/voeux/{encoded}"));
            let resp = self
                .client
                .get(&url)
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Flux Storage : {e}")))?;
            let resp = Self::check_status(resp, "open_media_stream").await?;
            let len = resp.content_length();
            let mime = resp
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("application/octet-stream")
                .to_string();
            let stream = resp
                .bytes_stream()
                .map_err(|e| AppError::Internal(format!("Lecture flux Storage : {e}")));
            let boxed: MediaByteStream = Box::pin(stream);
            Ok((boxed, len, mime))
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
            let resp = self
                .client
                .post(&self.rest_url("downloads"))
                .header("Prefer", "return=minimal")
                .json(&json!({
                    "kind": kind,
                    "message_ids": ids,
                    "audio_only": audio_only,
                    "item_count": item_count as i32,
                }))
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Journal téléchargement : {e}")))?;
            let _ = Self::check_status(resp, "log_download").await;
            Ok(())
        })
    }

    fn upload_object<'a>(
        &'a self,
        storage_path: &'a str,
        bytes: Bytes,
        mime: &'a str,
    ) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            let encoded = encode_storage_path(storage_path);
            let url = self.storage_url(&format!("object/voeux/{encoded}"));
            let resp = self
                .client
                .post(&url)
                .header("x-upsert", "true")
                .header(CONTENT_TYPE, mime)
                .body(bytes)
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Upload Storage : {e}")))?;
            Self::check_status(resp, "upload_object").await?;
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
            let _ = &self.service_key;
            if let Some(hash) = pin_hash {
                self.set_setting("pin_hash", &hash).await?;
            }

            // Remplace la configuration existante ou insère
            let _ = self
                .client
                .delete(&format!("{}?id=neq.00000000-0000-0000-0000-000000000000", self.rest_url("wedding_config")))
                .send()
                .await;
            let cfg_resp = self
                .client
                .post(&self.rest_url("wedding_config"))
                .header("Prefer", "return=minimal")
                .json(&json!({
                    "id": config.id,
                    "partner_one": config.partner_one,
                    "partner_two": config.partner_two,
                    "wedding_date": config.wedding_date,
                    "cover_image_url": config.cover_image_url,
                    "welcome_message": config.welcome_message,
                    "opens_at": config.opens_at,
                    "closes_at": config.closes_at,
                    "max_duration_seconds": config.max_duration_seconds,
                    "surprise_until": config.surprise_until,
                    "theme_overrides": config.theme_overrides,
                    "suggested_themes": config.suggested_themes,
                    "max_messages_per_guest": config.max_messages_per_guest,
                    "public_slug": config.public_slug,
                    "link_opens_count": config.link_opens_count,
                }))
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Seed wedding_config : {e}")))?;
            Self::check_status(cfg_resp, "seed_wedding_config").await?;

            if !guests.is_empty() {
                let g_url = format!("{}?on_conflict=slug", self.rest_url("guests"));
                let g_resp = self
                    .client
                    .post(&g_url)
                    .header("Prefer", "resolution=merge-duplicates,return=minimal")
                    .json(&guests)
                    .send()
                    .await
                    .map_err(|e| AppError::Internal(format!("Seed guests : {e}")))?;
                Self::check_status(g_resp, "seed_guests").await?;
            }

            if !messages.is_empty() {
                let m_url = format!("{}?on_conflict=id", self.rest_url("messages"));
                let m_resp = self
                    .client
                    .post(&m_url)
                    .header("Prefer", "resolution=merge-duplicates,return=minimal")
                    .json(&messages)
                    .send()
                    .await
                    .map_err(|e| AppError::Internal(format!("Seed messages : {e}")))?;
                Self::check_status(m_resp, "seed_messages").await?;
            }

            Ok(())
        })
    }

    fn record_link_open<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, Result<i64, AppError>> {
        Box::pin(async move {
            let url = self.rest_url("rpc/record_public_link_open");
            let resp = self
                .client
                .post(&url)
                .json(&json!({ "p_session_id": session_id }))
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("RPC link_open : {e}")))?;
            let resp = Self::check_status(resp, "record_link_open").await?;
            let count: i64 = resp.json().await.unwrap_or(0);
            Ok(count)
        })
    }

    fn find_guest_by_slug<'a>(&'a self, slug: &'a str) -> BoxFuture<'a, Result<Option<Guest>, AppError>> {
        Box::pin(async move {
            let url = format!(
                "{}?slug=eq.{}&select=*&limit=1",
                self.rest_url("guests"),
                percent_encode_component(slug)
            );
            let resp = self
                .client
                .get(&url)
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Recherche invité par slug : {e}")))?;
            let resp = Self::check_status(resp, "find_guest_by_slug").await?;
            let mut rows: Vec<Guest> = resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON find_guest_by_slug : {e}")))?;
            Ok(rows.pop())
        })
    }

    fn create_pending_message(
        &self,
        msg: Message,
        edit_token_hash: String,
        client_ip_hash: String,
        user_agent: String,
    ) -> BoxFuture<'_, Result<Message, AppError>> {
        Box::pin(async move {
            let resp = self
                .client
                .post(&self.rest_url("messages"))
                .header("Prefer", "return=representation")
                .json(&json!({
                    "id": msg.id,
                    "guest_id": msg.guest_id,
                    "guest_name": msg.guest_name,
                    "media_type": msg.media_type,
                    "storage_path": msg.storage_path,
                    "original_mime_type": msg.original_mime_type,
                    "duration_seconds": msg.duration_seconds,
                    "size_bytes": msg.size_bytes,
                    "theme_prompt": msg.theme_prompt,
                    "is_favorite": false,
                    "tags": msg.tags,
                    "private_note": "",
                    "listened": false,
                    "status": "pending",
                    "relation": msg.relation,
                    "edit_token_hash": edit_token_hash,
                    "client_ip_hash": client_ip_hash,
                    "user_agent": user_agent,
                }))
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Création message pending : {e}")))?;
            let resp = Self::check_status(resp, "create_pending_message").await?;
            let mut rows: Vec<Message> = resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON pending message : {e}")))?;
            rows.pop()
                .ok_or_else(|| AppError::Internal("Échec création message pending.".to_string()))
        })
    }

    fn create_signed_upload_target<'a>(
        &'a self,
        storage_path: &'a str,
    ) -> BoxFuture<'a, Result<SignedUploadTarget, AppError>> {
        Box::pin(async move {
            let encoded = encode_storage_path(storage_path);
            let url = self.storage_url(&format!("object/upload/sign/voeux/{encoded}"));
            let resp = self
                .client
                .post(&url)
                .json(&json!({}))
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("URL d'upload signée Storage : {e}")))?;
            let resp = Self::check_status(resp, "create_signed_upload_target").await?;
            let val: Value = resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON upload sign : {e}")))?;

            let raw_url = val
                .get("url")
                .or_else(|| val.get("signedUrl"))
                .or_else(|| val.get("signedURL"))
                .and_then(|v| v.as_str())
                .ok_or_else(|| AppError::Internal("URL d'upload signée absente de la réponse.".to_string()))?;

            let signed_upload_url = if raw_url.starts_with("http") {
                raw_url.to_string()
            } else if raw_url.starts_with("/storage/v1") {
                format!("{}{}", self.base_url, raw_url)
            } else {
                format!("{}/storage/v1{}", self.base_url, raw_url)
            };

            let tus_token = val
                .get("token")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or_else(|| {
                    signed_upload_url
                        .split("token=")
                        .nth(1)
                        .map(|s| s.split('&').next().unwrap_or("").to_string())
                        .filter(|s| !s.is_empty())
                });

            Ok(SignedUploadTarget {
                signed_upload_url,
                tus_endpoint: Some(format!("{}/storage/v1/upload/resumable/sign", self.base_url)),
                tus_token,
            })
        })
    }

    fn verify_uploaded_object<'a>(
        &'a self,
        storage_path: &'a str,
    ) -> BoxFuture<'a, Result<Option<(u64, Option<String>)>, AppError>> {
        Box::pin(async move {
            let encoded = encode_storage_path(storage_path);
            let url = self.storage_url(&format!("object/authenticated/voeux/{encoded}"));
            let resp = self
                .client
                .get(&url)
                .header("Range", "bytes=0-0")
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Vérification objet Storage : {e}")))?;

            if resp.status().as_u16() == 404 || resp.status().as_u16() == 400 {
                return Ok(None);
            }
            if !resp.status().is_success() {
                return Ok(None);
            }

            let mime = resp
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());

            let total_size = resp
                .headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok())
                .and_then(|cr| cr.split('/').nth(1))
                .and_then(|s| s.parse::<u64>().ok())
                .or_else(|| resp.content_length())
                .unwrap_or(0);

            Ok(Some((total_size, mime)))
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
            let linked_guest_id = if let Some(slug) = guest_slug {
                self.find_guest_by_slug(slug).await?.map(|g| g.id)
            } else {
                None
            };

            if let Some(gid) = linked_guest_id {
                let _ = self
                    .patch_guest(
                        gid,
                        GuestPatchRequest {
                            name: None,
                            email: None,
                            phone: None,
                            status: Some(GuestStatus::Recorded),
                        },
                    )
                    .await;
            }

            let mut body = serde_json::Map::new();
            body.insert("status".into(), json!("active"));
            body.insert("size_bytes".into(), json!(actual_size));
            body.insert("duration_seconds".into(), json!(duration_seconds.max(1)));
            if let Some(peaks) = waveform_peaks {
                body.insert("waveform_peaks".into(), json!(peaks));
            }
            if let Some(gid) = linked_guest_id {
                body.insert("guest_id".into(), json!(gid));
            }

            let url = format!(
                "{}?id=eq.{}&edit_token_hash=eq.{}",
                self.rest_url("messages"),
                id,
                percent_encode_component(edit_token_hash)
            );
            let resp = self
                .client
                .patch(&url)
                .header("Prefer", "return=representation")
                .json(&Value::Object(body))
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Activation message : {e}")))?;
            let resp = Self::check_status(resp, "complete_pending_message").await?;
            let mut rows: Vec<Message> = resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON complete_pending : {e}")))?;
            let updated = rows
                .pop()
                .ok_or_else(|| AppError::Unauthorized("Jeton ou message invalide.".to_string()))?;

            if let Some(old_id) = replace_id {
                let rep_url = format!(
                    "{}?id=eq.{}&edit_token_hash=eq.{}",
                    self.rest_url("messages"),
                    old_id,
                    percent_encode_component(edit_token_hash)
                );
                let _ = self
                    .client
                    .patch(&rep_url)
                    .json(&json!({
                        "status": "trashed",
                        "trashed_at": Utc::now(),
                        "replaced_by": id,
                    }))
                    .send()
                    .await;
            }

            Ok(updated)
        })
    }

    fn list_messages_by_edit_token<'a>(
        &'a self,
        edit_token_hash: &'a str,
    ) -> BoxFuture<'a, Result<Vec<Message>, AppError>> {
        Box::pin(async move {
            let url = format!(
                "{}?edit_token_hash=eq.{}&status=eq.active&select=*&order=created_at.desc",
                self.rest_url("messages"),
                percent_encode_component(edit_token_hash)
            );
            let resp = self
                .client
                .get(&url)
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Lecture messages invité : {e}")))?;
            let resp = Self::check_status(resp, "list_messages_by_edit_token").await?;
            let rows: Vec<Message> = resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON my-message : {e}")))?;
            Ok(rows)
        })
    }

    fn count_active_messages_by_edit_token<'a>(
        &'a self,
        edit_token_hash: &'a str,
    ) -> BoxFuture<'a, Result<usize, AppError>> {
        Box::pin(async move {
            Ok(self.list_messages_by_edit_token(edit_token_hash).await?.len())
        })
    }

    fn patch_message_by_edit_token<'a>(
        &'a self,
        id: Uuid,
        edit_token_hash: &'a str,
        patch: MyMessagePatchRequest,
    ) -> BoxFuture<'a, Result<Message, AppError>> {
        Box::pin(async move {
            let mut body = serde_json::Map::new();
            if let Some(name) = patch.guest_name {
                body.insert("guest_name".into(), json!(name));
            }
            if let Some(rel) = patch.relation {
                let t = rel.trim().to_string();
                body.insert("relation".into(), if t.is_empty() { Value::Null } else { json!(t) });
            }
            let url = format!(
                "{}?id=eq.{}&edit_token_hash=eq.{}&status=eq.active",
                self.rest_url("messages"),
                id,
                percent_encode_component(edit_token_hash)
            );
            let resp = self
                .client
                .patch(&url)
                .header("Prefer", "return=representation")
                .json(&Value::Object(body))
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Modification message invité : {e}")))?;
            let resp = Self::check_status(resp, "patch_message_by_edit_token").await?;
            let mut rows: Vec<Message> = resp
                .json()
                .await
                .map_err(|e| AppError::Internal(format!("JSON patch my-message : {e}")))?;
            rows.pop()
                .ok_or_else(|| AppError::Unauthorized("Impossible de modifier ce message.".to_string()))
        })
    }

    fn delete_message_by_edit_token<'a>(
        &'a self,
        id: Uuid,
        edit_token_hash: &'a str,
    ) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            let url = format!(
                "{}?id=eq.{}&edit_token_hash=eq.{}&select=storage_path",
                self.rest_url("messages"),
                id,
                percent_encode_component(edit_token_hash)
            );
            let resp = self
                .client
                .delete(&url)
                .header("Prefer", "return=representation")
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Suppression message invité : {e}")))?;
            let resp = Self::check_status(resp, "delete_message_by_edit_token").await?;
            let rows: Vec<Value> = resp.json().await.unwrap_or_default();
            let Some(first) = rows.first() else {
                return Err(AppError::Unauthorized(
                    "Vous ne pouvez supprimer que vos propres messages.".to_string(),
                ));
            };
            if let Some(path) = first.get("storage_path").and_then(|v| v.as_str()) {
                let del_url = self.storage_url("object/voeux");
                let _ = self
                    .client
                    .delete(&del_url)
                    .json(&json!({ "prefixes": [path] }))
                    .send()
                    .await;
            }
            Ok(())
        })
    }

    fn create_public_signed_media_url<'a>(
        &'a self,
        storage_path: &'a str,
        expires_in_secs: i64,
    ) -> BoxFuture<'a, Result<String, AppError>> {
        self.create_signed_media_url(storage_path, expires_in_secs)
    }
}
