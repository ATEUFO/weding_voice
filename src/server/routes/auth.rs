use std::net::SocketAddr;
use std::time::Instant;

use axum::extract::{ConnectInfo, Extension, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use chrono::{Duration, Utc};

use crate::server::auth::{
    build_clear_cookie, build_session_cookie, client_ip_from_request, create_session_jwt,
    ensure_constant_delay, hash_pin, verify_pin, LOCKOUT_WINDOW_MINUTES, MAX_FAILED_ATTEMPTS,
};
use crate::server::routes::AppState;
use crate::server::store::AppError;
use crate::shared::format::is_valid_pin;
use crate::shared::models::{GenericOkResponse, LoginRequest, LoginResponse, PinChangeRequest};

async fn resolve_pin_hash(state: &AppState) -> Result<String, AppError> {
    if let Some(hash) = state.store.get_setting("pin_hash").await? {
        return Ok(hash);
    }
    if let Some(ref env_hash) = state.config.admin_pin_hash {
        return Ok(env_hash.clone());
    }
    Err(AppError::BadRequest(
        "Aucun code PIN configuré. Lancez le script `set_pin` ou `seed`.".to_string(),
    ))
}

pub async fn login(
    State(state): State<AppState>,
    connect_info: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    Json(payload): Json<LoginRequest>,
) -> Result<impl IntoResponse, AppError> {
    let started = Instant::now();
    let ip = client_ip_from_request(&headers, connect_info.as_ref().map(|e| &e.0));
    let since = Utc::now() - Duration::minutes(LOCKOUT_WINDOW_MINUTES);

    let (failed_count, oldest_attempt) = state
        .store
        .count_recent_failed_attempts(&ip, since)
        .await?;

    if failed_count >= MAX_FAILED_ATTEMPTS {
        let retry_after = oldest_attempt
            .map(|oldest| {
                let unlock_at = oldest + Duration::minutes(LOCKOUT_WINDOW_MINUTES);
                (unlock_at - Utc::now()).num_seconds().max(1)
            })
            .unwrap_or(LOCKOUT_WINDOW_MINUTES * 60);
        ensure_constant_delay(started).await;
        return Err(AppError::TooManyRequests {
            message: "Trop de tentatives. Prenez une petite pause, vous pourrez réessayer dans quelques minutes.".to_string(),
            retry_after_seconds: retry_after,
        });
    }

    if !is_valid_pin(&payload.pin) {
        let _ = state.store.record_login_attempt(&ip, false).await;
        ensure_constant_delay(started).await;
        return Err(AppError::Unauthorized(
            "Le code PIN doit contenir 6 chiffres.".to_string(),
        ));
    }

    let pin_hash = match resolve_pin_hash(&state).await {
        Ok(h) => h,
        Err(err) => {
            ensure_constant_delay(started).await;
            return Err(err);
        }
    };

    let valid = verify_pin(&payload.pin, &pin_hash);
    let _ = state.store.record_login_attempt(&ip, valid).await;
    ensure_constant_delay(started).await;

    if !valid {
        let remaining = MAX_FAILED_ATTEMPTS.saturating_sub(failed_count + 1);
        let msg = if remaining == 0 {
            "Code PIN incorrect. Accès temporairement bloqué par sécurité.".to_string()
        } else if remaining == 1 {
            "Code PIN incorrect. Dernière tentative avant une pause de 15 minutes.".to_string()
        } else {
            format!("Code PIN incorrect. Il reste {remaining} tentatives.")
        };
        return Err(AppError::Unauthorized(msg));
    }

    let jwt = create_session_jwt(&state.config.session_secret, payload.remember_me)?;
    let cookie = build_session_cookie(&jwt, payload.remember_me, state.config.cookie_secure);

    let mut resp = (
        StatusCode::OK,
        Json(LoginResponse {
            ok: true,
            message: "Bienvenue dans votre carnet de vœux.".to_string(),
        }),
    )
        .into_response();

    if let Ok(val) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().insert(header::SET_COOKIE, val);
    }
    Ok(resp)
}

pub async fn logout(State(state): State<AppState>) -> impl IntoResponse {
    let cookie = build_clear_cookie(state.config.cookie_secure);
    let mut resp = (
        StatusCode::OK,
        Json(GenericOkResponse {
            ok: true,
            message: "Vous êtes déconnectés.".to_string(),
        }),
    )
        .into_response();
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().insert(header::SET_COOKIE, val);
    }
    resp
}

pub async fn change_pin(
    State(state): State<AppState>,
    Json(payload): Json<PinChangeRequest>,
) -> Result<Json<GenericOkResponse>, AppError> {
    if !is_valid_pin(&payload.current_pin)
        || !is_valid_pin(&payload.new_pin)
        || !is_valid_pin(&payload.confirm_pin)
    {
        return Err(AppError::BadRequest(
            "Chaque code PIN doit contenir exactement 6 chiffres.".to_string(),
        ));
    }

    if payload.new_pin != payload.confirm_pin {
        return Err(AppError::BadRequest(
            "Les deux saisies du nouveau code PIN ne correspondent pas.".to_string(),
        ));
    }

    let current_hash = resolve_pin_hash(&state).await?;
    if !verify_pin(&payload.current_pin, &current_hash) {
        return Err(AppError::Unauthorized(
            "L'ancien code PIN est incorrect.".to_string(),
        ));
    }

    let new_hash = hash_pin(&payload.new_pin)?;
    state.store.set_setting("pin_hash", &new_hash).await?;

    Ok(Json(GenericOkResponse {
        ok: true,
        message: "Votre code PIN a bien été mis à jour.".to_string(),
    }))
}
