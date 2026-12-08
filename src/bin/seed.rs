use bytes::Bytes;
use chrono::{Duration, Utc};
use sha2::{Digest, Sha256};
use uuid::Uuid;

fn deterministic_uuid(label: &str) -> Uuid {
    let hash = Sha256::digest(label.as_bytes());
    let mut b = [0u8; 16];
    b.copy_from_slice(&hash[..16]);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    Uuid::from_bytes(b)
}

use weding_voice::server::auth::hash_pin;
use weding_voice::server::build_store;
use weding_voice::server::config::ServerConfig;
use weding_voice::server::media_gen::{generate_demo_video_webm, generate_demo_wav, synthetic_peaks};
use weding_voice::shared::format::guest_slug_prefix;
use weding_voice::shared::models::{
    default_suggested_themes, Guest, GuestStatus, MediaType, Message, MessageStatus,
    ThemeOverrides, WeddingConfig,
};

struct MsgSeed {
    name: &'static str,
    media: MediaType,
    duration: i32,
    hours_ago: i64,
    fav: bool,
    listened: bool,
    tags: &'static [&'static str],
    note: &'static str,
    prompt: &'static str,
    trashed_days_ago: Option<i64>,
}

#[tokio::main]
async fn main() {
    let config = ServerConfig::from_env();
    let store = build_store(&config).expect("Impossible d'initialiser le stockage");
    let now = Utc::now();

    println!("Génération des données de démonstration pour Amir & Leslie...");

    let wedding_config = WeddingConfig {
        id: Uuid::parse_str("11111111-1111-4111-8111-111111111111").unwrap(),
        partner_one: "Amir".to_string(),
        partner_two: "Leslie".to_string(),
        wedding_date: now + Duration::days(142),
        cover_image_url: None,
        cover_signed_url: None,
        welcome_message: "Vos proches ont des choses à vous dire".to_string(),
        opens_at: Some(now - Duration::days(30)),
        closes_at: Some(now + Duration::days(120)),
        max_duration_seconds: 120,
        surprise_until: None,
        theme_overrides: ThemeOverrides::default(),
        suggested_themes: default_suggested_themes(),
        max_messages_per_guest: 2,
        public_slug: "amir-et-leslie".to_string(),
        link_opens_count: 42,
        created_at: now - Duration::days(30),
        updated_at: now,
    };

    let guest_defs: &[(&str, Option<&str>, Option<&str>, GuestStatus)] = &[
        ("Nadia Benali", Some("nadia.benali@exemple.fr"), Some("+33612457890"), GuestStatus::Recorded),
        ("Thomas & Camille Moreau", Some("thomas.moreau@exemple.fr"), Some("+33623568901"), GuestStatus::Recorded),
        ("Tonton Karim", Some("karim.m@exemple.fr"), Some("+33634679012"), GuestStatus::Recorded),
        ("Sophie Lefèvre", Some("sophie.lefevre@exemple.fr"), Some("+33645780123"), GuestStatus::Recorded),
        ("Mamie Danielle", None, Some("+33656891234"), GuestStatus::Recorded),
        ("Yassine & Claire", Some("yassine.c@exemple.fr"), Some("+33667902345"), GuestStatus::Recorded),
        ("Lucas Bernard", Some("lucas.bernard@exemple.fr"), Some("+33678013456"), GuestStatus::Recorded),
        ("Inès Khelifi", Some("ines.k@exemple.fr"), Some("+33689124567"), GuestStatus::Recorded),
        ("Marc-Antoine Delacroix", Some("ma.delacroix@exemple.fr"), Some("+33690235678"), GuestStatus::Recorded),
        ("Chloé & Hugo", Some("chloe.hugo@exemple.fr"), Some("+33601346789"), GuestStatus::Recorded),
        ("Tante Leïla", None, Some("+33611223344"), GuestStatus::Recorded),
        ("Julien Mercier", Some("julien.mercier@exemple.fr"), Some("+33622334455"), GuestStatus::Recorded),
        ("Manon Petit", Some("manon.petit@exemple.fr"), Some("+33633445566"), GuestStatus::Recorded),
        ("Driss Amrani", Some("driss.amrani@exemple.fr"), Some("+33644556677"), GuestStatus::Recorded),
        ("Céline & Olivier", Some("celine.o@exemple.fr"), Some("+33655667788"), GuestStatus::Recorded),
        ("Élodie Fontaine", Some("elodie.fontaine@exemple.fr"), Some("+33666778899"), GuestStatus::Opened),
        ("Mehdi Mansouri", Some("mehdi.m@exemple.fr"), Some("+33677889900"), GuestStatus::Opened),
        ("Romain Girard", Some("romain.girard@exemple.fr"), Some("+33688990011"), GuestStatus::LinkSent),
        ("Sarah & Antoine", Some("sarah.antoine@exemple.fr"), Some("+33699001122"), GuestStatus::LinkSent),
        ("Parrain Gérard", None, Some("+33612121212"), GuestStatus::LinkSent),
        ("Lina Haddad", Some("lina.haddad@exemple.fr"), Some("+33623232323"), GuestStatus::Invited),
        ("Bastien Roux", Some("bastien.roux@exemple.fr"), Some("+33634343434"), GuestStatus::Invited),
        ("Samira & Farid", Some("samira.farid@exemple.fr"), Some("+33645454545"), GuestStatus::Invited),
        ("Valérie Dubois", Some("valerie.dubois@exemple.fr"), Some("+33656565656"), GuestStatus::Invited),
    ];

    let mut guests = Vec::with_capacity(guest_defs.len());
    for (idx, (name, email, phone, status)) in guest_defs.iter().enumerate() {
        let id = deterministic_uuid(&format!("guest-{idx}-{name}"));
        let short_hash = &id.simple().to_string()[..8];
        let slug = format!("{}-{short_hash}", guest_slug_prefix(name));
        guests.push(Guest {
            id,
            name: (*name).to_string(),
            slug,
            email: email.map(str::to_string),
            phone: phone.map(str::to_string),
            status: *status,
            created_at: now - Duration::days(25 - (idx as i64 % 15)),
        });
    }

    let msg_defs: &[MsgSeed] = &[
        MsgSeed {
            name: "Nadia Benali",
            media: MediaType::Audio,
            duration: 54,
            hours_ago: 2,
            fav: true,
            listened: false,
            tags: &["famille", "émouvant"],
            note: "Discours magnifique de la sœur d'Amir — garder la fin à 0:41 pour l'ouverture du film.",
            prompt: "Votre plus beau souvenir avec Amir & Leslie ?",
            trashed_days_ago: None,
        },
        MsgSeed {
            name: "Thomas & Camille Moreau",
            media: MediaType::Video,
            duration: 28,
            hours_ago: 5,
            fav: true,
            listened: false,
            tags: &["amis", "drôle"],
            note: "Le toast improvisé depuis leur cuisine, super lumière !",
            prompt: "Un conseil pour les jeunes mariés ?",
            trashed_days_ago: None,
        },
        MsgSeed {
            name: "Mamie Danielle",
            media: MediaType::Audio,
            duration: 78,
            hours_ago: 14,
            fav: true,
            listened: true,
            tags: &["famille", "émouvant", "souvenir"],
            note: "À conserver absolument en entier. Voix très douce à 0:18.",
            prompt: "Un vœu pour leur avenir ensemble",
            trashed_days_ago: None,
        },
        MsgSeed {
            name: "Tonton Karim",
            media: MediaType::Audio,
            duration: 46,
            hours_ago: 26,
            fav: false,
            listened: false,
            tags: &["famille", "drôle"],
            note: "",
            prompt: "Une anecdote de voyage ou de fête",
            trashed_days_ago: None,
        },
        MsgSeed {
            name: "Sophie Lefèvre",
            media: MediaType::Video,
            duration: 24,
            hours_ago: 41,
            fav: false,
            listened: true,
            tags: &["amis", "émouvant"],
            note: "Très joli clin d'œil à la soirée de Lisbonne.",
            prompt: "Votre plus beau souvenir avec Amir & Leslie ?",
            trashed_days_ago: None,
        },
        MsgSeed {
            name: "Yassine & Claire",
            media: MediaType::Audio,
            duration: 63,
            hours_ago: 58,
            fav: true,
            listened: true,
            tags: &["amis", "musique"],
            note: "Ils ont fredonné le refrain de la rencontre !",
            prompt: "Une chanson qui vous fait penser à eux",
            trashed_days_ago: None,
        },
        MsgSeed {
            name: "Lucas Bernard",
            media: MediaType::Audio,
            duration: 31,
            hours_ago: 75,
            fav: false,
            listened: false,
            tags: &["amis"],
            note: "",
            prompt: "Un conseil pour les jeunes mariés ?",
            trashed_days_ago: None,
        },
        MsgSeed {
            name: "Inès Khelifi",
            media: MediaType::Audio,
            duration: 86,
            hours_ago: 98,
            fav: true,
            listened: true,
            tags: &["famille", "émouvant"],
            note: "Passer au montage à 0:32 — très fort émotionnellement.",
            prompt: "Ce que vous aimez le plus chez le couple",
            trashed_days_ago: None,
        },
        MsgSeed {
            name: "Marc-Antoine Delacroix",
            media: MediaType::Audio,
            duration: 39,
            hours_ago: 122,
            fav: false,
            listened: true,
            tags: &["amis", "drôle"],
            note: "",
            prompt: "Une anecdote secrète",
            trashed_days_ago: None,
        },
        MsgSeed {
            name: "Chloé & Hugo",
            media: MediaType::Video,
            duration: 22,
            hours_ago: 148,
            fav: false,
            listened: false,
            tags: &["amis", "souvenir"],
            note: "",
            prompt: "Un vœu pour leur voyage de noces",
            trashed_days_ago: None,
        },
        MsgSeed {
            name: "Tante Leïla",
            media: MediaType::Audio,
            duration: 67,
            hours_ago: 175,
            fav: true,
            listened: true,
            tags: &["famille", "émouvant"],
            note: "Bénédiction traditionnelle, moment précieux.",
            prompt: "Un vœu pour leur avenir ensemble",
            trashed_days_ago: None,
        },
        MsgSeed {
            name: "Julien Mercier",
            media: MediaType::Audio,
            duration: 25,
            hours_ago: 210,
            fav: false,
            listened: true,
            tags: &["amis"],
            note: "",
            prompt: "Un conseil pour les jeunes mariés ?",
            trashed_days_ago: None,
        },
        MsgSeed {
            name: "Manon Petit",
            media: MediaType::Audio,
            duration: 52,
            hours_ago: 245,
            fav: false,
            listened: true,
            tags: &["amis", "souvenir"],
            note: "Parle des études d'architecture de Leslie.",
            prompt: "Votre plus beau souvenir avec Amir & Leslie ?",
            trashed_days_ago: None,
        },
        MsgSeed {
            name: "Driss Amrani",
            media: MediaType::Audio,
            duration: 43,
            hours_ago: 290,
            fav: false,
            listened: true,
            tags: &["famille", "musique"],
            note: "",
            prompt: "Une chanson qui vous fait penser à eux",
            trashed_days_ago: None,
        },
        MsgSeed {
            name: "Céline & Olivier",
            media: MediaType::Audio,
            duration: 59,
            hours_ago: 340,
            fav: false,
            listened: true,
            tags: &["amis", "drôle"],
            note: "Très bon rythme pour le générique de fin.",
            prompt: "Un mot pour le grand jour",
            trashed_days_ago: None,
        },
        // 2 messages dans la corbeille pour tester /admin/corbeille
        MsgSeed {
            name: "Test Micro Roméo",
            media: MediaType::Audio,
            duration: 20,
            hours_ago: 360,
            fav: false,
            listened: true,
            tags: &["test"],
            note: "Essai micro coupé trop tôt.",
            prompt: "Un mot pour le grand jour",
            trashed_days_ago: Some(2),
        },
        MsgSeed {
            name: "Brouillon Pauline",
            media: MediaType::Audio,
            duration: 23,
            hours_ago: 410,
            fav: false,
            listened: true,
            tags: &[],
            note: "Doublon avant ré-enregistrement.",
            prompt: "Un mot pour le grand jour",
            trashed_days_ago: Some(19),
        },
    ];

    let mut messages = Vec::with_capacity(msg_defs.len());

    for (idx, item) in msg_defs.iter().enumerate() {
        let id = deterministic_uuid(&format!("msg-{idx}-{}", item.name));
        let guest_id = guests
            .iter()
            .find(|g| g.name == item.name)
            .map(|g| g.id);
        let created_at = now - Duration::hours(item.hours_ago);

        let (storage_path, mime, data, peaks) = match item.media {
            MediaType::Video => {
                if let Some(webm) = generate_demo_video_webm(item.duration as u32, idx + 1) {
                    (
                        format!("messages/{id}.webm"),
                        "video/webm".to_string(),
                        webm,
                        synthetic_peaks(idx + 1, 48),
                    )
                } else {
                    let (wav, p) = generate_demo_wav(item.duration as u32, idx + 1);
                    (
                        format!("messages/{id}.wav"),
                        "audio/wav".to_string(),
                        wav,
                        p,
                    )
                }
            }
            MediaType::Audio => {
                let (wav, p) = generate_demo_wav(item.duration as u32, idx + 1);
                (
                    format!("messages/{id}.wav"),
                    "audio/wav".to_string(),
                    wav,
                    p,
                )
            }
        };

        let size_bytes = data.len() as i64;
        store
            .upload_object(&storage_path, Bytes::from(data), &mime)
            .await
            .expect("Échec d'upload du fichier média de démonstration");

        let (status, trashed_at) = match item.trashed_days_ago {
            Some(days) => (MessageStatus::Trashed, Some(now - Duration::days(days))),
            None => (MessageStatus::Active, None),
        };

        messages.push(Message {
            id,
            guest_id,
            guest_name: item.name.to_string(),
            media_type: item.media,
            storage_path,
            normalized_path: None,
            original_mime_type: mime,
            duration_seconds: item.duration,
            size_bytes,
            theme_prompt: Some(item.prompt.to_string()),
            waveform_peaks: Some(peaks),
            is_favorite: item.fav,
            tags: item.tags.iter().map(|s| (*s).to_string()).collect(),
            private_note: item.note.to_string(),
            listened: item.listened,
            status,
            trashed_at,
            relation: item.tags.first().map(|s| (*s).to_string()),
            replaced_by: None,
            created_at,
            updated_at: created_at,
        });
    }

    // 2 messages "pending" à nettoyer (> 24h) et 1 message remplacé pour valider la migration 002
    let nadia_active_id = messages.first().map(|m| m.id);
    for (p_idx, hours_old) in [30i64, 28i64].into_iter().enumerate() {
        let pid = deterministic_uuid(&format!("pending-seed-{p_idx}"));
        let p_created = now - Duration::hours(hours_old);
        messages.push(Message {
            id: pid,
            guest_id: None,
            guest_name: format!("Upload interrompu {}", p_idx + 1),
            media_type: MediaType::Audio,
            storage_path: format!("messages/{pid}.webm"),
            normalized_path: None,
            original_mime_type: "audio/webm".to_string(),
            duration_seconds: 12,
            size_bytes: 64_000,
            theme_prompt: Some("Un message libre".to_string()),
            waveform_peaks: None,
            is_favorite: false,
            tags: vec![],
            private_note: String::new(),
            listened: false,
            status: MessageStatus::Pending,
            trashed_at: None,
            relation: Some("Ami(e)".to_string()),
            replaced_by: None,
            created_at: p_created,
            updated_at: p_created,
        });
    }

    if let Some(target_id) = nadia_active_id {
        let rid = deterministic_uuid("replaced-seed-nadia-v1");
        let (wav, peaks) = generate_demo_wav(18, 99);
        let r_path = format!("messages/{rid}.wav");
        let r_size = wav.len() as i64;
        store
            .upload_object(&r_path, Bytes::from(wav), "audio/wav")
            .await
            .expect("Upload version remplacée");
        let r_created = now - Duration::hours(4);
        messages.push(Message {
            id: rid,
            guest_id: None,
            guest_name: "Nadia Benali (prise 1)".to_string(),
            media_type: MediaType::Audio,
            storage_path: r_path,
            normalized_path: None,
            original_mime_type: "audio/wav".to_string(),
            duration_seconds: 18,
            size_bytes: r_size,
            theme_prompt: Some("Un souvenir avec eux".to_string()),
            waveform_peaks: Some(peaks),
            is_favorite: false,
            tags: vec!["famille".to_string()],
            private_note: "Remplacé par la nouvelle prise de Nadia.".to_string(),
            listened: true,
            status: MessageStatus::Trashed,
            trashed_at: Some(now - Duration::hours(2)),
            relation: Some("Famille".to_string()),
            replaced_by: Some(target_id),
            created_at: r_created,
            updated_at: now - Duration::hours(2),
        });
    }

    let default_pin_hash = hash_pin("123456").expect("Hash PIN démo");
    store
        .seed_data(wedding_config, guests, messages, Some(default_pin_hash))
        .await
        .expect("Échec du seed en base de données");

    println!("Seed terminé avec succès !");
    println!("- 15 messages actifs (audio + vidéo) + 2 en corbeille");
    println!("- 24 invités répartis sur tous les statuts");
    println!("- Code PIN administrateur par défaut : 123456");
}
