use std::collections::HashSet;
use std::sync::Arc;

use async_zip::tokio::write::ZipFileWriter;
use async_zip::{Compression, ZipEntryBuilder};
use axum::body::Body;
use futures::io::AsyncWriteExt;
use futures::StreamExt;
use tokio_util::io::ReaderStream;

use crate::server::store::{AppError, DataStore};
use crate::shared::format::{
    escape_csv_field, extension_from_mime_or_path, format_duration_hms,
    sanitize_download_filename,
};
use crate::shared::models::{MediaType, Message, WeddingConfig};

/// Crée un flux HTTP Body qui génère l'archive ZIP à la volée (jamais chargée en mémoire complète).
pub fn create_streaming_zip_body(
    store: Arc<dyn DataStore>,
    config: WeddingConfig,
    messages: Vec<Message>,
) -> Result<Body, AppError> {
    let (writer, reader) = tokio::io::duplex(64 * 1024);

    tokio::spawn(async move {
        if let Err(err) = write_zip_stream(writer, store, config, messages).await {
            eprintln!("[zip-stream] erreur lors du streaming ZIP : {err}");
        }
    });

    let stream = ReaderStream::new(reader);
    Ok(Body::from_stream(stream))
}

async fn write_zip_stream(
    writer: tokio::io::DuplexStream,
    store: Arc<dyn DataStore>,
    config: WeddingConfig,
    messages: Vec<Message>,
) -> Result<(), String> {
    let mut zip = ZipFileWriter::with_tokio(writer);

    // 1. Générer et écrire liste.csv en tête d'archive (UTF-8 avec BOM pour Excel)
    let mut csv = String::from("\u{FEFF}Nom,Type,Durée,Date,Favori,Tags,Note,Fichier\n");
    let mut used_names = HashSet::new();
    let mut file_names = Vec::with_capacity(messages.len());

    for msg in &messages {
        let ext = extension_from_mime_or_path(&msg.original_mime_type, &msg.storage_path);
        let base_name = sanitize_download_filename(
            &config.partner_one,
            &config.partner_two,
            &msg.guest_name,
            msg.created_at,
            &ext,
        );
        let unique_name = deduplicate_filename(&base_name, &mut used_names);

        let kind_label = match msg.media_type {
            MediaType::Audio => "Audio",
            MediaType::Video => "Vidéo",
        };
        let duration_label = format_duration_hms(msg.duration_seconds as i64);
        let date_label = msg.created_at.format("%Y-%m-%d %H:%M").to_string();
        let fav_label = if msg.is_favorite { "Oui" } else { "Non" };
        let tags_joined = msg.tags.join(" | ");

        csv.push_str(&format!(
            "{},{},{},{},{},{},{},{}\n",
            escape_csv_field(&msg.guest_name),
            kind_label,
            duration_label,
            date_label,
            fav_label,
            escape_csv_field(&tags_joined),
            escape_csv_field(&msg.private_note),
            escape_csv_field(&unique_name),
        ));
        file_names.push(unique_name);
    }

    let csv_opts = ZipEntryBuilder::new("liste.csv".into(), Compression::Deflate);
    zip.write_entry_whole(csv_opts, csv.as_bytes())
        .await
        .map_err(|e| format!("Écriture liste.csv : {e}"))?;

    // 2. Diffuser chaque fichier média flux par flux sans buffer complet
    for (msg, filename) in messages.iter().zip(file_names.into_iter()) {
        let Ok((mut media_stream, _len, _mime)) = store.open_media_stream(&msg.storage_path).await
        else {
            continue;
        };

        let entry_opts = ZipEntryBuilder::new(filename.into(), Compression::Stored);
        let mut entry_writer = zip
            .write_entry_stream(entry_opts)
            .await
            .map_err(|e| format!("Ouverture entrée ZIP : {e}"))?;

        while let Some(chunk_res) = media_stream.next().await {
            let chunk = chunk_res.map_err(|e| format!("Lecture chunk média : {e:?}"))?;
            entry_writer
                .write_all(&chunk)
                .await
                .map_err(|e| format!("Écriture chunk ZIP : {e}"))?;
        }

        entry_writer
            .close()
            .await
            .map_err(|e| format!("Fermeture entrée ZIP : {e}"))?;
    }

    zip.close()
        .await
        .map_err(|e| format!("Finalisation archive ZIP : {e}"))?;
    Ok(())
}

fn deduplicate_filename(base: &str, used: &mut HashSet<String>) -> String {
    if used.insert(base.to_string()) {
        return base.to_string();
    }
    let (stem, ext) = match base.rsplit_once('.') {
        Some((s, e)) => (s, Some(e)),
        None => (base, None),
    };
    let mut counter = 2usize;
    loop {
        let candidate = match ext {
            Some(e) => format!("{stem}_{counter}.{e}"),
            None => format!("{stem}_{counter}"),
        };
        if used.insert(candidate.clone()) {
            return candidate;
        }
        counter += 1;
    }
}
