use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub port: u16,
    pub public_app_url: String,
    pub session_secret: String,
    pub cookie_secure: bool,
    pub supabase_url: Option<String>,
    pub supabase_service_role_key: Option<String>,
    pub admin_pin_hash: Option<String>,
    pub dist_dir: PathBuf,
    pub local_demo_dir: PathBuf,
    pub max_audio_size_bytes: u64,
    pub max_video_size_bytes: u64,
    pub turnstile_site_key: Option<String>,
    pub turnstile_secret_key: Option<String>,
}

impl ServerConfig {
    pub fn from_env() -> Self {
        let _ = dotenvy::dotenv();

        let port = std::env::var("PORT")
            .ok()
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(3000);

        let public_app_url = non_empty_env("PUBLIC_APP_URL")
            .unwrap_or_else(|| format!("http://127.0.0.1:{port}"));

        let session_secret = non_empty_env("SESSION_SECRET").unwrap_or_else(|| {
            eprintln!("[avertissement] SESSION_SECRET absent dans .env : utilisation d'un secret de développement local.");
            "dev-secret-amir-leslie-voeux-2026-ne-pas-utiliser-en-production".to_string()
        });

        let cookie_secure = std::env::var("COOKIE_SECURE")
            .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(false);

        let supabase_url = non_empty_env("SUPABASE_URL").map(|s| s.trim_end_matches('/').to_string());
        let supabase_service_role_key = non_empty_env("SUPABASE_SERVICE_ROLE_KEY");
        let admin_pin_hash = non_empty_env("ADMIN_PIN_HASH");

        let dist_dir = non_empty_env("DIST_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("dist"));

        let local_demo_dir = non_empty_env("LOCAL_DEMO_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(".local-demo"));

        let max_audio_size_bytes = std::env::var("MAX_AUDIO_SIZE_BYTES")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(15 * 1024 * 1024);

        let max_video_size_bytes = std::env::var("MAX_VIDEO_SIZE_BYTES")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(150 * 1024 * 1024);

        let turnstile_site_key = non_empty_env("TURNSTILE_SITE_KEY");
        let turnstile_secret_key = non_empty_env("TURNSTILE_SECRET_KEY");

        Self {
            port,
            public_app_url: public_app_url.trim_end_matches('/').to_string(),
            session_secret,
            cookie_secure,
            supabase_url,
            supabase_service_role_key,
            admin_pin_hash,
            dist_dir,
            local_demo_dir,
            max_audio_size_bytes,
            max_video_size_bytes,
            turnstile_site_key,
            turnstile_secret_key,
        }
    }

    pub fn is_supabase_enabled(&self) -> bool {
        self.supabase_url.is_some() && self.supabase_service_role_key.is_some()
    }
}

fn non_empty_env(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}
