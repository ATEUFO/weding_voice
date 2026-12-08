#[cfg(feature = "csr")]
fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(weding_voice::client::App);
}

#[cfg(not(feature = "csr"))]
fn main() {
    eprintln!("Ce binaire est le frontend WebAssembly (compilez avec `trunk build`).");
    eprintln!("Pour lancer le serveur complet : `cargo run --features server --bin server`.");
}
