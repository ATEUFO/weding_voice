pub mod auth;
pub mod config;
pub mod media_gen;
pub mod rate_limit;
pub mod routes;
pub mod store;
pub mod zip_stream;

use std::sync::Arc;

use crate::server::config::ServerConfig;
use crate::server::store::local::LocalDemoStore;
use crate::server::store::supabase::SupabaseStore;
use crate::server::store::{AppError, DataStore};

pub fn build_store(config: &ServerConfig) -> Result<Arc<dyn DataStore>, AppError> {
    if let (Some(url), Some(key)) = (&config.supabase_url, &config.supabase_service_role_key) {
        let store = SupabaseStore::new(url.clone(), key.clone())?;
        Ok(Arc::new(store))
    } else {
        let store = LocalDemoStore::new(config.local_demo_dir.clone(), config.session_secret.clone())?;
        Ok(Arc::new(store))
    }
}
