use weding_voice::server::auth::hash_pin;
use weding_voice::server::build_store;
use weding_voice::server::config::ServerConfig;
use weding_voice::shared::format::is_valid_pin;

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let pin = args
        .get(1)
        .cloned()
        .or_else(|| std::env::var("ADMIN_PIN").ok())
        .unwrap_or_else(|| {
            eprintln!("Usage : cargo run --features server --bin set_pin -- <6_CHIFFRES>");
            std::process::exit(1);
        });

    if !is_valid_pin(&pin) {
        eprintln!("Erreur : le code PIN doit contenir exactement 6 chiffres (ex. 123456).");
        std::process::exit(1);
    }

    let config = ServerConfig::from_env();
    let store = build_store(&config).expect("Impossible d'initialiser le stockage");
    let hash = hash_pin(&pin).expect("Échec du hachage Argon2id");

    store
        .set_setting("pin_hash", &hash)
        .await
        .expect("Impossible d'enregistrer le hash dans settings");

    println!("Code PIN mis à jour avec succès dans la table `settings`.");
    println!("Optionnel pour .env : ADMIN_PIN_HASH='{hash}'");
}
