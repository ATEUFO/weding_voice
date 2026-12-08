use axum::extract::{Multipart, State};
use axum::Json;
use uuid::Uuid;

use crate::server::routes::AppState;
use crate::server::store::AppError;
use crate::shared::models::{WeddingConfig, WeddingConfigPatchRequest};

pub async fn get_config(State(state): State<AppState>) -> Result<Json<WeddingConfig>, AppError> {
    let config = state.store.get_config().await?;
    Ok(Json(config))
}

pub async fn patch_config(
    State(state): State<AppState>,
    Json(payload): Json<WeddingConfigPatchRequest>,
) -> Result<Json<WeddingConfig>, AppError> {
    if let Some(ref p1) = payload.partner_one
        && p1.trim().is_empty()
    {
        return Err(AppError::BadRequest(
            "Le prénom du premier marié est requis.".to_string(),
        ));
    }
    if let Some(ref p2) = payload.partner_two
        && p2.trim().is_empty()
    {
        return Err(AppError::BadRequest(
            "Le prénom du second marié est requis.".to_string(),
        ));
    }
    if let Some(dur) = payload.max_duration_seconds
        && !(15..=600).contains(&dur)
    {
        return Err(AppError::BadRequest(
            "La durée maximale doit être comprise entre 15 et 600 secondes.".to_string(),
        ));
    }
    let updated = state.store.patch_config(payload).await?;
    Ok(Json(updated))
}

pub async fn upload_cover(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Result<Json<WeddingConfig>, AppError> {
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("Lecture du fichier : {e}")))?
    {
        let field_name = field.name().unwrap_or("");
        if field_name != "file" && field_name != "cover" {
            continue;
        }
        let mime = field
            .content_type()
            .unwrap_or("image/jpeg")
            .to_ascii_lowercase();
        let ext = if mime.contains("png") {
            "png"
        } else if mime.contains("webp") {
            "webp"
        } else if mime.contains("jpeg") || mime.contains("jpg") {
            "jpg"
        } else {
            return Err(AppError::BadRequest(
                "Format d'image non supporté (JPG, PNG ou WebP uniquement).".to_string(),
            ));
        };

        let bytes = field
            .bytes()
            .await
            .map_err(|e| AppError::BadRequest(format!("Téléversement impossible : {e}")))?;

        if bytes.is_empty() || bytes.len() > 8 * 1024 * 1024 {
            return Err(AppError::BadRequest(
                "L'image de couverture doit peser moins de 8 Mo.".to_string(),
            ));
        }

        let storage_path = format!("covers/cover-{}.{ext}", Uuid::new_v4().simple());
        let updated = state
            .store
            .set_cover_image(&storage_path, bytes, &mime)
            .await?;
        return Ok(Json(updated));
    }

    Err(AppError::BadRequest(
        "Aucun fichier image reçu dans la requête.".to_string(),
    ))
}
