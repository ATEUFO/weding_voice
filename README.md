# Amir & Leslie — Carnet de vœux (Espace Admin)

Plateforme d'administration des vœux vocaux et vidéo pour le mariage d'**Amir & Leslie**, développée intégralement en **Rust** avec **Leptos (WASM CSR)**, **Axum**, **Supabase (Postgres + Storage privé)**, **WaveSurfer.js** (import paresseux) et **ZIP en streaming**.

Tout le code source applicatif Rust est organisé dans `src/` :
- `src/shared/` : modèles de données et formateurs partagés client/serveur
- `src/server/` : authentification PIN (Argon2id + JWT `HttpOnly`), anti brute-force, adaptateurs Supabase / démo locale, streaming ZIP (`async_zip`) + `liste.csv`, routes API `/api/admin/*`
- `src/client/` : interface Leptos (`pages/`, `components/`, `state/`, `api.rs`)
- `src/bin/` : `server` (serveur web), `seed` (jeu de démonstration complet), `set_pin` (initialisation/changement de PIN en CLI)

---

## Prérequis

- **Rust** (stable + cible `wasm32-unknown-unknown`) :
  ```bash
  rustup target add wasm32-unknown-unknown
  ```
- **Trunk** (compilation du frontend Leptos WASM) :
  ```bash
  cargo install trunk
  ```
- *(Optionnel pour générer des vidéos de démonstration WebM lors du seed)* : `gst-launch-1.0` (sinon des pistes audio WAV de secours sont générées automatiquement).

---

## Configuration de Supabase

1. Créez un projet Supabase.
2. Dans **SQL Editor**, exécutez le script [`supabase/migrations/001_initial_schema.sql`](supabase/migrations/001_initial_schema.sql).
   - Crée les tables `wedding_config`, `guests`, `messages`, `settings`, `login_attempts`, `downloads`
   - Active **Row Level Security (RLS)** sur toutes les tables (aucun accès `anon` direct)
   - Crée le bucket privé **`voeux`** (`public = false`)
   - Crée la fonction RPC `get_admin_dashboard_stats()` et la fonction de purge à 30 jours `purge_expired_trashed_messages()`
3. *(Optionnel)* Planifiez la purge automatique de la corbeille via `pg_cron` dans Supabase :
   ```sql
   select cron.schedule('purge-voeux-corbeille', '0 3 * * *', $$select public.purge_expired_trashed_messages();$$);
   ```

---

## Variables d'environnement

Copiez `.env.example` vers `.env` puis renseignez vos clés :

```bash
cp .env.example .env
```

| Variable | Description | Défaut |
|---|---|---|
| `PORT` | Port HTTP du serveur Axum | `3000` |
| `PUBLIC_APP_URL` | URL publique servant de base aux liens d'invités | `http://127.0.0.1:3000` |
| `SESSION_SECRET` | Secret aléatoire (>= 32 car.) pour signer les JWT et jetons média | *(dev uniquement)* |
| `COOKIE_SECURE` | Mettre `true` en production HTTPS | `false` |
| `SUPABASE_URL` | URL de votre projet Supabase (`https://xxx.supabase.co`) | *(mode démo local si vide)* |
| `SUPABASE_SERVICE_ROLE_KEY` | Clé `service_role` Supabase (côté serveur uniquement) | *(mode démo local si vide)* |
| `ADMIN_PIN_HASH` | Hash Argon2id optionnel du code PIN à 6 chiffres | *(lu depuis `settings`)* |

> Si `SUPABASE_URL` et `SUPABASE_SERVICE_ROLE_KEY` sont vides, le serveur démarre en **mode démo local sécurisé** (`.local-demo/`) avec la même architecture de protection PIN et d'URLs signées temporaires.

---

## Initialisation & Lancement

1. **Définir le code PIN** (ou utiliser le seed qui crée le PIN `123456` par défaut) :
   ```bash
   cargo run --features server --bin set_pin -- 123456
   ```

2. **Peupler les données de démonstration** (15 vœux actifs + 2 en corbeille + 24 invités + vrais médias audio/vidéo) :
   ```bash
   cargo run --features server --bin seed
   ```

3. **Lancer l'application complète en une commande** :
   ```bash
   ./dev.sh
   ```
   Puis ouvrez `http://127.0.0.1:3000/admin` (code PIN démo : `123456`).

---

## Raccourcis clavier (Espace Admin)

- `Espace` : Lecture / Pause du message actif
- `←` / `→` : Message précédent / suivant
- `F` : Ajouter ou retirer des favoris
- `D` : Télécharger le message actif

---

## Déploiement en production

### Sur Vercel (sans port, runtime Rust natif `vercel_runtime`)
Le projet est prêt pour Vercel grâce à [`api/handler.rs`](api/handler.rs) et [`vercel.json`](vercel.json) :
1. Exécutez `001_initial_schema.sql` et `002_guest_portal.sql` dans Supabase, puis initialisez le PIN avec `cargo run --bin set_pin -- 012027`.
2. Dans **Vercel Dashboard → Project Settings → Environment Variables** (Production), configurez (sans `PORT`) :
   - `SUPABASE_URL`
   - `SUPABASE_SERVICE_ROLE_KEY` (`sb_secret_...`)
   - `SESSION_SECRET` (chaîne aléatoire longue)
   - `COOKIE_SECURE=true`
   - `PUBLIC_APP_URL=https://votre-domaine.vercel.app`
3. Déployez via GitHub ou `vercel --prod`.

### Sur VPS / Fly.io / Railway / Render
Le serveur `server` sert à la fois les fichiers statiques compilés dans `dist/` et toutes les routes API `/api/admin/*` et `/api/public/*` :

```bash
trunk build --release
cargo build --release --bin server
```

Déployez le binaire `target/release/server` avec le dossier `dist/` derrière Nginx/Caddy TLS (`COOKIE_SECURE=true`).

---

## Espace Invité & Partage (`/`, `/voeux`, `/amir-et-leslie`, `/qr`)

L'espace invité est servi directement sur la racine `/` (ainsi que `/voeux`, `/voeux/:slug` et l'URL courte configurable `public_slug`, par défaut `/amir-et-leslie`).

### Migration SQL complémentaire (`002_guest_portal.sql`)
Exécutez également [`supabase/migrations/002_guest_portal.sql`](supabase/migrations/002_guest_portal.sql) dans le **SQL Editor** de Supabase :
- Ajoute `edit_token_hash`, `relation`, `client_ip_hash`, `user_agent`, `replaced_by` et le statut `pending` sur `messages`
- Ajoute `suggested_themes`, `max_messages_per_guest`, `public_slug` et `link_opens_count` sur `wedding_config`
- Crée la table `link_opens`, la fonction `record_public_link_open` et `purge_stale_pending_messages()` (purge des uploads `pending` > 24 h, planifiable avec `pg_cron`)

### Fonctionnalités invité
- Parcours mobile-first en 8 étapes (`360–430 px`, `100dvh`, zones tactiles ≥ 48 px, safe areas iOS/Android)
- Détection des navigateurs intégrés (WhatsApp, Instagram, Facebook, Messenger, TikTok, LinkedIn) avec ouverture directe dans Safari/Chrome et plan B d'import de fichier (`<input capture>`)
- Enregistrement audio & vidéo (`MediaRecorder`), VU-mètre (`AnalyserNode`), Wake Lock, gestion des interruptions, sauvegarde locale **IndexedDB** et upload direct vers Supabase Storage (protocole **TUS** en morceaux de 6 Mo pour les vidéos + backoff exponentiel)
- Identité légère sans compte via `edit_token` (haché SHA-256 côté serveur) pour écouter, remplacer ou supprimer ses propres messages
- Aperçu de partage Open Graph (`/og-image.png` 1200×630), manifeste PWA (`/manifest.webmanifest`) et page admin **`/qr`** avec export QR code HD (PNG/SVG) et carton imprimable


..check