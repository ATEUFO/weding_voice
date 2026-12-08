use std::net::SocketAddr;
use std::sync::Arc;

use weding_voice::server::build_store;
use weding_voice::server::config::ServerConfig;
use weding_voice::server::rate_limit::SlidingRateLimiter;
use weding_voice::server::routes::{build_router, AppState};

#[tokio::main]
async fn main() {
    let config = Arc::new(ServerConfig::from_env());
    let store = build_store(&config).expect("Impossible d'initialiser le stockage");
    let public_rate_limiter = Arc::new(SlidingRateLimiter::default());

    let mode = if config.is_supabase_enabled() {
        "Supabase (Postgres + Storage privé 'voeux')"
    } else {
        "Démo locale sécurisée (.local-demo/)"
    };

    let addr = SocketAddr::from(([0, 0, 0, 0], config.port));
    println!("Amir & Leslie — Espace Invité & Admin prêts sur http://127.0.0.1:{}", config.port);
    println!("Mode de données : {mode}");

    let state = AppState {
        config,
        store,
        public_rate_limiter,
    };
    let app = build_router(state);

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("Impossible de lier le port HTTP");

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .expect("Erreur fatale du serveur Axum");
}
