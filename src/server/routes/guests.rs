use axum::extract::{Path, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use uuid::Uuid;

use crate::server::routes::AppState;
use crate::server::store::AppError;
use crate::shared::format::{escape_csv_field, guest_slug_prefix, parse_guest_csv};
use crate::shared::models::{
    Guest, GuestCreateRequest, GuestImportRequest, GuestImportResponse, GuestListResponse,
    GuestPatchRequest,
};

fn build_unguessable_slug(name: &str) -> String {
    let prefix = guest_slug_prefix(name);
    let token = Uuid::new_v4().simple().to_string();
    let suffix = &token[..8];
    format!("{prefix}-{suffix}")
}

pub async fn list_guests(State(state): State<AppState>) -> Result<Json<GuestListResponse>, AppError> {
    let items = state.store.list_guests().await?;
    Ok(Json(GuestListResponse {
        items,
        public_app_url: state.config.public_app_url.clone(),
    }))
}

pub async fn create_guest(
    State(state): State<AppState>,
    Json(payload): Json<GuestCreateRequest>,
) -> Result<(StatusCode, Json<Guest>), AppError> {
    let name = payload.name.trim();
    if name.is_empty() || name.len() > 140 {
        return Err(AppError::BadRequest(
            "Le nom de l'invité est requis (140 caractères max).".to_string(),
        ));
    }
    let slug = build_unguessable_slug(name);
    let guest = state.store.create_guest(payload, slug).await?;
    Ok((StatusCode::CREATED, Json(guest)))
}

pub async fn patch_guest(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(payload): Json<GuestPatchRequest>,
) -> Result<Json<Guest>, AppError> {
    if let Some(ref name) = payload.name
        && name.trim().is_empty()
    {
        return Err(AppError::BadRequest(
            "Le nom de l'invité ne peut pas être vide.".to_string(),
        ));
    }
    let updated = state.store.patch_guest(id, payload).await?;
    Ok(Json(updated))
}

pub async fn import_guests(
    State(state): State<AppState>,
    Json(payload): Json<GuestImportRequest>,
) -> Result<Json<GuestImportResponse>, AppError> {
    let parsed = parse_guest_csv(&payload.csv_content);
    if parsed.is_empty() {
        return Err(AppError::BadRequest(
            "Aucune ligne valide détectée dans le CSV (format attendu : Nom, Email, Téléphone).".to_string(),
        ));
    }

    let rows: Vec<(String, Option<String>, Option<String>, String)> = parsed
        .into_iter()
        .map(|(name, email, phone)| {
            let slug = build_unguessable_slug(&name);
            (name, email, phone, slug)
        })
        .collect();

    let (guests, skipped) = state.store.import_guests(rows).await?;
    let imported = guests.len();
    Ok(Json(GuestImportResponse {
        imported,
        skipped,
        guests,
    }))
}

pub async fn export_guests_csv(State(state): State<AppState>) -> Result<impl IntoResponse, AppError> {
    let guests = state.store.list_guests().await?;
    let base_url = &state.config.public_app_url;

    let mut csv = String::from("\u{FEFF}Nom,Email,Téléphone,Statut,Lien,Ajouté le\n");
    for g in guests {
        let link = format!("{base_url}/voeux/{}", g.slug);
        csv.push_str(&format!(
            "{},{},{},{},{},{}\n",
            escape_csv_field(&g.name),
            escape_csv_field(g.email.as_deref().unwrap_or("")),
            escape_csv_field(g.phone.as_deref().unwrap_or("")),
            escape_csv_field(g.status.label_fr()),
            escape_csv_field(&link),
            g.created_at.format("%Y-%m-%d"),
        ));
    }

    let mut resp = (StatusCode::OK, csv).into_response();
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/csv; charset=utf-8"),
    );
    resp.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"Amir-Leslie_Invites.csv\""),
    );
    Ok(resp)
}
