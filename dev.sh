#!/usr/bin/env bash
set -euo pipefail

export PATH="/home/arthur/.cargo/bin:$PATH"

if ! command -v trunk >/dev/null 2>&1; then
  echo "Erreur : trunk introuvable dans PATH." >&2
  exit 1
fi

echo "1/2 Compilation du frontend Leptos (WASM)..."
trunk build

echo "2/2 Lancement du serveur Axum + Supabase..."
exec cargo run --features server --bin server
