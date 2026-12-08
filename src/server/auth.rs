use std::net::SocketAddr;
use std::time::{Duration, Instant};

use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::body::Body;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::Utc;
use hmac::{Hmac, Mac};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

use crate::server::routes::AppState;
use crate::server::store::AppError;
use crate::shared::format::is_valid_pin;

pub const SESSION_COOKIE_NAME: &str = "wedding_admin_session";
pub const MAX_FAILED_ATTEMPTS: usize = 5;
pub const LOCKOUT_WINDOW_MINUTES: i64 = 15;
const CONSTANT_LOGIN_DELAY_MS: u64 = 350;

#[derive(Debug, Serialize, Deserialize)]
pub struct SessionClaims {
    pub sub: String,
    pub iat: usize,
    pub exp: usize,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SignedMediaPayload {
    pub path: String,
    pub exp: i64,
}

pub fn hash_pin(pin: &str) -> Result<String, AppError> {
    if !is_valid_pin(pin) {
        return Err(AppError::BadRequest(
            "Le code PIN doit contenir exactement 6 chiffres.".to_string(),
        ));
    }
    let salt = SaltString::generate(&mut OsRng);
    let argon2 = Argon2::default();
    argon2
        .hash_password(pin.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| AppError::Internal(format!("Échec du chiffrement du PIN : {e}")))
}

pub fn verify_pin(pin: &str, hash: &str) -> bool {
    if !is_valid_pin(pin) {
        return false;
    }
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(pin.as_bytes(), &parsed)
        .is_ok()
}

pub fn create_session_jwt(secret: &str, remember_me: bool) -> Result<String, AppError> {
    let now = Utc::now().timestamp() as usize;
    let ttl_secs = if remember_me {
        7 * 24 * 3600
    } else {
        12 * 3600
    };
    let claims = SessionClaims {
        sub: "amir-leslie-admin".to_string(),
        iat: now,
        exp: now + ttl_secs,
    };
    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )
    .map_err(|e| AppError::Internal(format!("Impossible de créer le jeton de session : {e}")))
}

pub fn verify_session_jwt(token: &str, secret: &str) -> Option<SessionClaims> {
    let validation = Validation::default();
    decode::<SessionClaims>(
        token,
        &DecodingKey::from_secret(secret.as_bytes()),
        &validation,
    )
    .ok()
    .map(|data| data.claims)
}

pub fn build_session_cookie(token: &str, remember_me: bool, secure: bool) -> String {
    let mut parts = vec![
        format!("{SESSION_COOKIE_NAME}={token}"),
        "Path=/".to_string(),
        "HttpOnly".to_string(),
        "SameSite=Lax".to_string(),
    ];
    if remember_me {
        parts.push(format!("Max-Age={}", 7 * 24 * 3600));
    }
    if secure {
        parts.push("Secure".to_string());
    }
    parts.join("; ")
}

pub fn build_clear_cookie(secure: bool) -> String {
    let mut parts = vec![
        format!("{SESSION_COOKIE_NAME}="),
        "Path=/".to_string(),
        "HttpOnly".to_string(),
        "SameSite=Lax".to_string(),
        "Max-Age=0".to_string(),
    ];
    if secure {
        parts.push("Secure".to_string());
    }
    parts.join("; ")
}

pub fn extract_cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let cookie_header = headers.get(header::COOKIE)?.to_str().ok()?;
    for item in cookie_header.split(';') {
        let trimmed = item.trim();
        if let Some((k, v)) = trimmed.split_once('=')
            && k.trim() == name
        {
            let val = v.trim();
            if !val.is_empty() {
                return Some(val);
            }
        }
    }
    None
}

pub fn extract_client_ip(headers: &HeaderMap, peer: Option<SocketAddr>) -> String {
    if let Some(forwarded) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok())
        && let Some(first) = forwarded.split(',').next()
    {
        let ip = first.trim();
        if !ip.is_empty() {
            return ip.to_string();
        }
    }
    if let Some(real_ip) = headers.get("x-real-ip").and_then(|v| v.to_str().ok()) {
        let ip = real_ip.trim();
        if !ip.is_empty() {
            return ip.to_string();
        }
    }
    peer.map(|addr| addr.ip().to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string())
}

/// Maintient un temps de réponse minimal constant pour limiter les attaques temporelles.
pub async fn ensure_constant_delay(started: Instant) {
    let target = Duration::from_millis(CONSTANT_LOGIN_DELAY_MS);
    let elapsed = started.elapsed();
    if elapsed < target {
        tokio::time::sleep(target - elapsed).await;
    }
}

/// Génère un jeton HMAC-SHA256 à durée limitée pour l'accès privé aux médias locaux.
pub fn sign_media_token(storage_path: &str, secret: &str, expires_in_secs: i64) -> Result<String, AppError> {
    let payload = SignedMediaPayload {
        path: storage_path.to_string(),
        exp: Utc::now().timestamp() + expires_in_secs,
    };
    let json = serde_json::to_vec(&payload)
        .map_err(|e| AppError::Internal(format!("Sérialisation jeton média : {e}")))?;
    let payload_b64 = URL_SAFE_NO_PAD.encode(json);

    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes())
        .map_err(|e| AppError::Internal(format!("HMAC média : {e}")))?;
    mac.update(payload_b64.as_bytes());
    let sig_b64 = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    Ok(format!("{payload_b64}.{sig_b64}"))
}

pub fn verify_media_token(token: &str, secret: &str) -> Result<String, AppError> {
    let Some((payload_b64, sig_b64)) = token.split_once('.') else {
        return Err(AppError::Unauthorized("Lien média invalide.".to_string()));
    };
    let sig_bytes = URL_SAFE_NO_PAD
        .decode(sig_b64)
        .map_err(|_| AppError::Unauthorized("Signature média invalide.".to_string()))?;

    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes())
        .map_err(|e| AppError::Internal(format!("HMAC média : {e}")))?;
    mac.update(payload_b64.as_bytes());
    mac.verify_slice(&sig_bytes)
        .map_err(|_| AppError::Unauthorized("Signature média refusée.".to_string()))?;

    let payload_bytes = URL_SAFE_NO_PAD
        .decode(payload_b64)
        .map_err(|_| AppError::Unauthorized("Jeton média illisible.".to_string()))?;
    let payload: SignedMediaPayload = serde_json::from_slice(&payload_bytes)
        .map_err(|_| AppError::Unauthorized("Contenu média invalide.".to_string()))?;

    if payload.exp < Utc::now().timestamp() {
        return Err(AppError::Unauthorized(
            "Ce lien temporaire a expiré. Rechargez le message.".to_string(),
        ));
    }

    Ok(payload.path)
}

pub fn has_valid_session(headers: &HeaderMap, secret: &str) -> bool {
    let Some(token) = extract_cookie(headers, SESSION_COOKIE_NAME) else {
        return false;
    };
    verify_session_jwt(token, secret).is_some()
}

/// Middleware protégeant toutes les routes `/api/admin/*` (hors `/api/admin/login`).
pub async fn require_api_auth(
    State(state): State<AppState>,
    req: Request<Body>,
    next: Next,
) -> Response {
    let path = req.uri().path();
    if path == "/login"
        || path == "/logout"
        || path == "/api/admin/login"
        || path == "/api/admin/logout"
        || path == "/api/health"
    {
        return next.run(req).await;
    }

    if has_valid_session(req.headers(), &state.config.session_secret) {
        next.run(req).await
    } else {
        AppError::Unauthorized("Session expirée ou manquante. Veuillez saisir le code PIN.".to_string())
            .into_response()
    }
}

/// Middleware serveur protégeant toutes les pages `/admin`, `/admin/*` (hors `/admin/login`) et `/qr`.
pub async fn require_page_auth(
    State(state): State<AppState>,
    req: Request<Body>,
    next: Next,
) -> Response {
    let path = req.uri().path();
    if path == "/admin/login" || path == "/admin/login/" {
        return next.run(req).await;
    }
    if path == "/admin" || path.starts_with("/admin/") || path == "/qr" || path.starts_with("/qr/") {
        if has_valid_session(req.headers(), &state.config.session_secret) {
            return next.run(req).await;
        }
        return Redirect::temporary("/admin/login").into_response();
    }
    next.run(req).await
}

pub fn client_ip_from_request(headers: &HeaderMap, connect_info: Option<&ConnectInfo<SocketAddr>>) -> String {
    extract_client_ip(headers, connect_info.map(|c| c.0))
}

pub fn is_valid_admin_redirect(status: StatusCode) -> bool {
    status.is_redirection()
}
