use std::sync::Arc;

use tower::ServiceBuilder;
use vercel_runtime::axum::VercelLayer;
use vercel_runtime::{run, Error};

use weding_voice::server::build_store;
use weding_voice::server::config::ServerConfig;
use weding_voice::server::rate_limit::SlidingRateLimiter;
use weding_voice::server::routes::{build_router, AppState};

#[tokio::main]
async fn main() -> Result<(), Error> {
    let config = Arc::new(ServerConfig::from_env());
    let store = build_store(&config).map_err(|e| format!("Initialisation stockage : {e}"))?;
    let public_rate_limiter = Arc::new(SlidingRateLimiter::default());

    let state = AppState {
        config,
        store,
        public_rate_limiter,
    };

    let router = build_router(state);
    let app = ServiceBuilder::new()
        .layer(VercelLayer::new())
        .service(router);

    run(app).await
}
