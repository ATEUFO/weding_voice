use chrono::{DateTime, Datelike, Duration, Utc};

pub fn is_valid_pin(pin: &str) -> bool {
    pin.len() == 6 && pin.chars().all(|c| c.is_ascii_digit())
}

/// Formate une durée en secondes sous forme mm:ss ou hh:mm:ss
pub fn format_duration_hms(seconds: i64) -> String {
    let s = seconds.max(0);
    let hours = s / 3600;
    let mins = (s % 3600) / 60;
    let secs = s % 60;
    if hours > 0 {
        format!("{hours:02}:{mins:02}:{secs:02}")
    } else {
        format!("{mins:02}:{secs:02}")
    }
}

/// Formate une durée courte pour un lecteur (ex: 1:24)
pub fn format_duration_short(seconds: f64) -> String {
    let total = seconds.max(0.0).floor() as i64;
    let hours = total / 3600;
    let mins = (total % 3600) / 60;
    let secs = total % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins}:{secs:02}")
    }
}

/// Formate une taille en octets en français lisible
pub fn format_file_size(bytes: i64) -> String {
    if bytes < 1024 {
        format!("{bytes} o")
    } else if bytes < 1024 * 1024 {
        let kb = bytes as f64 / 1024.0;
        format!("{kb:.0} Ko")
    } else {
        let mb = bytes as f64 / (1024.0 * 1024.0);
        format!("{mb:.1} Mo").replace('.', ",")
    }
}

/// Formate une date relative chaleureuse en français
pub fn format_relative_date_fr(dt: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let diff = now.signed_duration_since(dt);
    if diff < Duration::minutes(1) {
        "À l'instant".to_string()
    } else if diff < Duration::hours(1) {
        let mins = diff.num_minutes();
        format!("Il y a {mins} min")
    } else if diff < Duration::hours(24) {
        let hours = diff.num_hours();
        if hours == 1 {
            "Il y a 1 heure".to_string()
        } else {
            format!("Il y a {hours} heures")
        }
    } else if diff < Duration::days(2) {
        "Hier".to_string()
    } else if diff < Duration::days(14) {
        let days = diff.num_days();
        format!("Il y a {days} jours")
    } else {
        format_date_fr(dt)
    }
}

pub fn format_date_fr(dt: DateTime<Utc>) -> String {
    let month = match dt.month() {
        1 => "janv.",
        2 => "févr.",
        3 => "mars",
        4 => "avr.",
        5 => "mai",
        6 => "juin",
        7 => "juil.",
        8 => "août",
        9 => "sept.",
        10 => "oct.",
        11 => "nov.",
        _ => "déc.",
    };
    format!("{} {} {}", dt.day(), month, dt.year())
}

/// Nettoie un segment de texte pour un nom de fichier sûr sans accents ni caractères spéciaux
pub fn slugify_ascii(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut last_dash = true;
    for ch in input.chars() {
        let mapped = match ch {
            'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' | 'À' | 'Á' | 'Â' | 'Ä' | 'Ã' | 'Å' => Some('a'),
            'ç' | 'Ç' => Some('c'),
            'è' | 'é' | 'ê' | 'ë' | 'È' | 'É' | 'Ê' | 'Ë' => Some('e'),
            'ì' | 'í' | 'î' | 'ï' | 'Ì' | 'Í' | 'Î' | 'Ï' => Some('i'),
            'ñ' | 'Ñ' => Some('n'),
            'ò' | 'ó' | 'ô' | 'ö' | 'õ' | 'Ò' | 'Ó' | 'Ô' | 'Ö' | 'Õ' => Some('o'),
            'ù' | 'ú' | 'û' | 'ü' | 'Ù' | 'Ú' | 'Û' | 'Ü' => Some('u'),
            'ý' | 'ÿ' | 'Ý' | 'Ÿ' => Some('y'),
            'œ' | 'Œ' => {
                out.push_str("oe");
                last_dash = false;
                continue;
            }
            'æ' | 'Æ' => {
                out.push_str("ae");
                last_dash = false;
                continue;
            }
            c if c.is_ascii_alphanumeric() => Some(c),
            _ => None,
        };
        if let Some(c) = mapped {
            out.push(c);
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "Invite".to_string()
    } else {
        out
    }
}

pub fn extension_from_mime_or_path(mime: &str, path: &str) -> String {
    let lower_mime = mime.to_ascii_lowercase();
    if lower_mime.contains("wav") {
        return "wav".to_string();
    }
    if lower_mime.contains("webm") {
        return "webm".to_string();
    }
    if lower_mime.contains("mp4") || lower_mime.contains("m4a") {
        if lower_mime.starts_with("video/") {
            return "mp4".to_string();
        }
        return "m4a".to_string();
    }
    if lower_mime.contains("ogg") || lower_mime.contains("opus") {
        return "ogg".to_string();
    }
    if lower_mime.contains("mpeg") || lower_mime.contains("mp3") {
        return "mp3".to_string();
    }
    path.rsplit('.')
        .next()
        .filter(|ext| ext.len() <= 5 && ext.chars().all(|c| c.is_ascii_alphanumeric()))
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_else(|| "bin".to_string())
}

/// Construit le nom de fichier propre exigé : Amir-Leslie_NomInvite_AAAA-MM-JJ.ext
pub fn sanitize_download_filename(
    partner_one: &str,
    partner_two: &str,
    guest_name: &str,
    created_at: DateTime<Utc>,
    ext: &str,
) -> String {
    let p1 = slugify_ascii(partner_one);
    let p2 = slugify_ascii(partner_two);
    let guest = slugify_ascii(guest_name);
    let date = created_at.format("%Y-%m-%d");
    let clean_ext = ext.trim_start_matches('.').to_ascii_lowercase();
    format!("{p1}-{p2}_{guest}_{date}.{clean_ext}")
}

/// Génère un slug lisible + non devinable pour les URLs d'invités
pub fn guest_slug_prefix(name: &str) -> String {
    slugify_ascii(name).to_ascii_lowercase()
}

/// Extrait les initiales d'un nom d'invité (2 lettres maximum)
pub fn initials_for_name(name: &str) -> String {
    let parts: Vec<&str> = name.split_whitespace().filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        [] => "?".to_string(),
        [one] => one.chars().take(2).collect::<String>().to_uppercase(),
        [first, .., last] => {
            let mut s = String::new();
            if let Some(c) = first.chars().next() {
                s.push(c);
            }
            if let Some(c) = last.chars().next() {
                s.push(c);
            }
            s.to_uppercase()
        }
    }
}

/// Couleur d'avatar pastel déterministe basée sur le nom
pub fn avatar_tone_index(name: &str) -> usize {
    let sum: usize = name.bytes().map(|b| b as usize).sum();
    sum % 6
}

/// Compte à rebours jusqu'au mariage en français
pub fn wedding_countdown_fr(wedding_date: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let days = (wedding_date.date_naive() - now.date_naive()).num_days();
    if days > 1 {
        format!("Dans {days} jours")
    } else if days == 1 {
        "Demain !".to_string()
    } else if days == 0 {
        "C'est aujourd'hui !".to_string()
    } else if days == -1 {
        "Hier".to_string()
    } else {
        format!("Il y a {} jours", -days)
    }
}

/// Génère un lien WhatsApp (wa.me) avec message chaleureux pré-rempli
pub fn whatsapp_reminder_url(
    phone: Option<&str>,
    guest_name: &str,
    invite_link: &str,
    partner_one: &str,
    partner_two: &str,
) -> String {
    let digits: String = phone
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    let first_name = guest_name.split_whitespace().next().unwrap_or(guest_name);
    let text = format!(
        "Coucou {first_name} ! Pour le mariage de {partner_one} & {partner_two}, nous préparons un joli montage avec les messages vocaux de nos proches. Si tu as 1 petite minute, tu peux enregistrer ton vœu ici : {invite_link} 💌"
    );
    let encoded = percent_encode_component(&text);
    if digits.is_empty() {
        format!("https://wa.me/?text={encoded}")
    } else {
        format!("https://wa.me/{digits}?text={encoded}")
    }
}

pub fn percent_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            b' ' => out.push_str("%20"),
            other => {
                out.push('%');
                out.push_str(&format!("{other:02X}"));
            }
        }
    }
    out
}

/// Parseur CSV léger supportant ',' ou ';' et les champs entre guillemets
pub fn parse_guest_csv(content: &str) -> Vec<(String, Option<String>, Option<String>)> {
    let mut rows = Vec::new();
    let mut lines = content.lines().peekable();
    let Some(first_line) = lines.peek().copied() else {
        return rows;
    };
    let delimiter = if first_line.matches(';').count() > first_line.matches(',').count() {
        ';'
    } else {
        ','
    };

    for (idx, raw_line) in content.lines().enumerate() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() {
            continue;
        }
        let cols = split_csv_line(line, delimiter);
        if cols.is_empty() {
            continue;
        }
        // Ignorer la ligne d'en-tête éventuelle
        if idx == 0 {
            let lower = cols[0].to_ascii_lowercase();
            if lower == "nom" || lower == "name" || lower == "invité" || lower == "invite" {
                continue;
            }
        }
        let name = cols[0].trim().to_string();
        if name.is_empty() {
            continue;
        }
        let email = cols
            .get(1)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let phone = cols
            .get(2)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        rows.push((name, email, phone));
    }
    rows
}

fn split_csv_line(line: &str, delimiter: char) -> Vec<String> {
    let mut cols = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '"' {
            if in_quotes && chars.peek() == Some(&'"') {
                cur.push('"');
                chars.next();
            } else {
                in_quotes = !in_quotes;
            }
        } else if c == delimiter && !in_quotes {
            cols.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    cols.push(cur);
    cols
}

pub fn escape_csv_field(value: &str) -> String {
    if value.contains(',') || value.contains('"') || value.contains('\n') || value.contains('\r') {
        let escaped = value.replace('"', "\"\"");
        format!("\"{escaped}\"")
    } else {
        value.to_string()
    }
}

/// Nettoie et valide le nom saisi par l'invité (supprime les balises HTML, espaces multiples).
pub fn sanitize_guest_name(input: &str) -> Result<String, &'static str> {
    let mut cleaned = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag && !c.is_control() => cleaned.push(c),
            _ => {}
        }
    }
    let normalized = cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let char_len = normalized.chars().count();
    if char_len < 2 {
        return Err("Dites-nous qui vous êtes (au moins 2 caractères).");
    }
    if char_len > 60 {
        return Err("Votre nom ne doit pas dépasser 60 caractères.");
    }
    Ok(normalized)
}

/// Vérifie la liste blanche stricte des types MIME autorisés pour les messages invités.
pub fn is_allowed_guest_mime(mime: &str, media_type: crate::shared::models::MediaType) -> bool {
    let base = mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match media_type {
        crate::shared::models::MediaType::Audio => matches!(
            base.as_str(),
            "audio/webm" | "audio/mp4" | "audio/mpeg" | "audio/mp3" | "audio/x-m4a" | "audio/m4a" | "audio/wav" | "audio/ogg"
        ),
        crate::shared::models::MediaType::Video => matches!(
            base.as_str(),
            "video/webm" | "video/mp4" | "video/quicktime"
        ),
    }
}

pub fn clean_extension_from_mime(mime: &str, media_type: crate::shared::models::MediaType) -> &'static str {
    let base = mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match (media_type, base.as_str()) {
        (_, "audio/webm") => "webm",
        (crate::shared::models::MediaType::Video, "video/webm") => "webm",
        (_, "audio/mp4" | "audio/x-m4a" | "audio/m4a") => "m4a",
        (_, "audio/mpeg" | "audio/mp3") => "mp3",
        (_, "audio/wav") => "wav",
        (_, "audio/ogg") => "ogg",
        (_, "video/mp4") => "mp4",
        (_, "video/quicktime") => "mov",
        (crate::shared::models::MediaType::Audio, _) => "webm",
        (crate::shared::models::MediaType::Video, _) => "mp4",
    }
}
