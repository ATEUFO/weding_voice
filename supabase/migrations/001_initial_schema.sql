-- Migration initiale : Plateforme de vœux vocaux & vidéo — Amir & Leslie
-- Compatible Supabase (Postgres 15+) avec bucket privé "voeux", RLS et RPC agrégé

create extension if not exists "pgcrypto";

-- 1. Configuration du mariage (une seule ligne active)
create table if not exists public.wedding_config (
  id uuid primary key default gen_random_uuid(),
  partner_one text not null default 'Amir',
  partner_two text not null default 'Leslie',
  wedding_date timestamptz not null default '2027-06-19T15:00:00Z',
  cover_image_url text,
  welcome_message text not null default 'Vos proches ont des choses à vous dire',
  opens_at timestamptz,
  closes_at timestamptz,
  max_duration_seconds integer not null default 120 check (max_duration_seconds between 15 and 600),
  surprise_until timestamptz,
  theme_overrides jsonb not null default '{"mode":"auto","palette":"ivoire-rose"}'::jsonb,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);

-- 2. Invités (prêt pour l'interface invité et le suivi admin)
create table if not exists public.guests (
  id uuid primary key default gen_random_uuid(),
  name text not null,
  slug text not null unique,
  email text,
  phone text,
  status text not null default 'invited' check (status in ('invited', 'link_sent', 'opened', 'recorded')),
  created_at timestamptz not null default now()
);

-- 3. Messages (vœux audio et vidéo)
create table if not exists public.messages (
  id uuid primary key default gen_random_uuid(),
  guest_id uuid references public.guests(id) on delete set null,
  guest_name text not null,
  media_type text not null check (media_type in ('audio', 'video')),
  storage_path text not null,
  normalized_path text,
  original_mime_type text not null default 'audio/wav',
  duration_seconds integer not null default 0 check (duration_seconds >= 0),
  size_bytes bigint not null default 0 check (size_bytes >= 0),
  theme_prompt text,
  waveform_peaks jsonb,
  is_favorite boolean not null default false,
  tags text[] not null default '{}',
  private_note text not null default '',
  listened boolean not null default false,
  status text not null default 'active' check (status in ('active', 'trashed')),
  trashed_at timestamptz,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);

-- 4. Paramètres techniques (hash du code PIN, etc.)
create table if not exists public.settings (
  key text primary key,
  value text not null,
  updated_at timestamptz not null default now()
);

-- 5. Journal des tentatives de connexion PIN (anti brute-force par IP)
create table if not exists public.login_attempts (
  id uuid primary key default gen_random_uuid(),
  ip text not null,
  attempted_at timestamptz not null default now(),
  success boolean not null default false
);

-- 6. Journal des téléchargements (optionnel)
create table if not exists public.downloads (
  id uuid primary key default gen_random_uuid(),
  kind text not null check (kind in ('single', 'zip_selection', 'zip_favorites', 'zip_all', 'backup')),
  message_ids uuid[] not null default '{}',
  audio_only boolean not null default false,
  item_count integer not null default 0,
  created_at timestamptz not null default now()
);

-- Index utiles pour la performance
create index if not exists idx_messages_status_created_at on public.messages (status, created_at desc);
create index if not exists idx_messages_favorites_active on public.messages (is_favorite) where status = 'active';
create index if not exists idx_messages_guest_id on public.messages (guest_id);
create index if not exists idx_messages_tags_gin on public.messages using gin (tags);
create index if not exists idx_messages_trashed_at on public.messages (trashed_at) where status = 'trashed';
create index if not exists idx_guests_slug on public.guests (slug);
create index if not exists idx_guests_status on public.guests (status);
create index if not exists idx_login_attempts_ip_time on public.login_attempts (ip, attempted_at desc);

-- Trigger updated_at automatique
create or replace function public.touch_updated_at()
returns trigger
language plpgsql
as $$
begin
  new.updated_at = now();
  return new;
end;
$$;

drop trigger if exists trg_wedding_config_updated_at on public.wedding_config;
create trigger trg_wedding_config_updated_at
  before update on public.wedding_config
  for each row execute function public.touch_updated_at();

drop trigger if exists trg_messages_updated_at on public.messages;
create trigger trg_messages_updated_at
  before update on public.messages
  for each row execute function public.touch_updated_at();

-- Bucket de stockage privé "voeux" (aucun accès public)
insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types)
values (
  'voeux',
  'voeux',
  false,
  104857600,
  array['audio/webm', 'audio/ogg', 'audio/mp4', 'audio/m4a', 'audio/mpeg', 'audio/wav', 'video/webm', 'video/mp4', 'image/jpeg', 'image/png', 'image/webp']
)
on conflict (id) do update
set public = false,
    file_size_limit = excluded.file_size_limit;

-- Sécurité RLS : tout est verrouillé pour anon / authenticated ;
-- seul le backend Rust authentifié via service_role accède aux tables et au bucket.
alter table public.wedding_config enable row level security;
alter table public.guests enable row level security;
alter table public.messages enable row level security;
alter table public.settings enable row level security;
alter table public.login_attempts enable row level security;
alter table public.downloads enable row level security;

-- RPC agrégée unique pour le tableau de bord admin
create or replace function public.get_admin_dashboard_stats()
returns jsonb
language sql
stable
security definer
as $$
  with msg_stats as (
    select
      count(*) filter (where status = 'active')::bigint as total_messages,
      coalesce(sum(duration_seconds) filter (where status = 'active'), 0)::bigint as total_duration_seconds,
      count(*) filter (where status = 'active' and listened = false)::bigint as unlistened_count,
      count(*) filter (where status = 'active' and is_favorite = true)::bigint as favorite_count,
      count(*) filter (where status = 'active' and media_type = 'audio')::bigint as audio_count,
      count(*) filter (where status = 'active' and media_type = 'video')::bigint as video_count,
      count(*) filter (where status = 'trashed')::bigint as trashed_count
    from public.messages
  ),
  guest_stats as (
    select
      count(*)::bigint as guests_total,
      count(*) filter (where status = 'recorded')::bigint as guests_responded
    from public.guests
  ),
  recent_msgs as (
    select coalesce(jsonb_agg(m order by m.created_at desc), '[]'::jsonb) as items
    from (
      select
        id, guest_id, guest_name, media_type, storage_path, normalized_path,
        original_mime_type, duration_seconds, size_bytes, theme_prompt,
        waveform_peaks, is_favorite, tags, private_note, listened, status,
        trashed_at, created_at, updated_at
      from public.messages
      where status = 'active'
      order by created_at desc
      limit 5
    ) m
  )
  select jsonb_build_object(
    'total_messages', msg_stats.total_messages,
    'total_duration_seconds', msg_stats.total_duration_seconds,
    'unlistened_count', msg_stats.unlistened_count,
    'favorite_count', msg_stats.favorite_count,
    'audio_count', msg_stats.audio_count,
    'video_count', msg_stats.video_count,
    'trashed_count', msg_stats.trashed_count,
    'guests_total', guest_stats.guests_total,
    'guests_responded', guest_stats.guests_responded,
    'recent_messages', recent_msgs.items
  )
  from msg_stats, guest_stats, recent_msgs;
$$;

-- Purge automatique des messages mis à la corbeille depuis plus de 30 jours.
-- Planifiable via pg_cron sur Supabase :
-- select cron.schedule('purge-voeux-corbeille', '0 3 * * *', $$select public.purge_expired_trashed_messages();$$);
create or replace function public.purge_expired_trashed_messages()
returns table(deleted_id uuid, deleted_storage_path text)
language sql
security definer
as $$
  delete from public.messages
  where status = 'trashed'
    and coalesce(trashed_at, updated_at) < now() - interval '30 days'
  returning id, storage_path;
$$;
