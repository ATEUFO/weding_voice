-- Migration 002 : Espace Invité, partage QR/OG, suivi des ouvertures et upload sécurisé
-- Additive : ne modifie ni ne supprime les données existantes créées par 001_initial_schema.sql

-- 1. Extensions sur la table messages
alter table public.messages
  add column if not exists edit_token_hash text,
  add column if not exists relation text,
  add column if not exists client_ip_hash text,
  add column if not exists user_agent text,
  add column if not exists replaced_by uuid references public.messages(id) on delete set null;

-- Mise à jour de la contrainte status pour autoriser "pending"
do $$
declare
  c_name text;
begin
  select conname into c_name
  from pg_constraint
  where conrelid = 'public.messages'::regclass
    and contype = 'c'
    and pg_get_constraintdef(oid) ilike '%status%';
  if c_name is not null then
    execute format('alter table public.messages drop constraint %I', c_name);
  end if;
end $$;

alter table public.messages
  add constraint messages_status_check check (status in ('pending', 'active', 'trashed'));

create index if not exists idx_messages_edit_token_hash
  on public.messages (edit_token_hash)
  where edit_token_hash is not null;

create index if not exists idx_messages_pending_created
  on public.messages (created_at)
  where status = 'pending';

-- 2. Extensions sur la table wedding_config
alter table public.wedding_config
  add column if not exists suggested_themes text[] not null default array[
    'Un souvenir avec eux',
    'Un conseil pour leur couple',
    'Ce que j''aime chez Amir',
    'Ce que j''aime chez Leslie',
    'Un vœu pour leur avenir',
    'Un message libre'
  ],
  add column if not exists max_messages_per_guest integer not null default 2 check (max_messages_per_guest between 1 and 10),
  add column if not exists public_slug text not null default 'amir-et-leslie',
  add column if not exists link_opens_count bigint not null default 0;

-- 3. Table link_opens (compteur anonyme d'ouvertures par session, aucune donnée personnelle)
create table if not exists public.link_opens (
  id uuid primary key default gen_random_uuid(),
  session_id text not null unique,
  opened_at timestamptz not null default now()
);

alter table public.link_opens enable row level security;

-- 4. Fonction atomique pour incrémenter link_opens_count une fois par session
create or replace function public.record_public_link_open(p_session_id text)
returns bigint
language plpgsql
security definer
as $$
declare
  inserted_count integer := 0;
  new_total bigint := 0;
begin
  insert into public.link_opens (session_id)
  values (p_session_id)
  on conflict (session_id) do nothing;

  get diagnostics inserted_count = row_count;

  if inserted_count > 0 then
    update public.wedding_config
    set link_opens_count = link_opens_count + 1
    returning link_opens_count into new_total;
  else
    select coalesce(max(link_opens_count), 0) into new_total from public.wedding_config;
  end if;

  return coalesce(new_total, 0);
end;
$$;

-- 5. Purge des uploads "pending" abandonnés depuis plus de 24 heures
-- Planifiable via pg_cron sur Supabase :
-- select cron.schedule('purge-pending-voeux', '15 * * * *', $$select public.purge_stale_pending_messages();$$);
create or replace function public.purge_stale_pending_messages()
returns table(deleted_id uuid, deleted_storage_path text)
language sql
security definer
as $$
  delete from public.messages
  where status = 'pending'
    and created_at < now() - interval '24 hours'
  returning id, storage_path;
$$;

-- 6. Mise à jour du RPC stats admin pour inclure link_opens_count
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
  cfg_stats as (
    select coalesce(max(link_opens_count), 0)::bigint as link_opens_count
    from public.wedding_config
  ),
  recent_msgs as (
    select coalesce(jsonb_agg(m order by m.created_at desc), '[]'::jsonb) as items
    from (
      select
        id, guest_id, guest_name, media_type, storage_path, normalized_path,
        original_mime_type, duration_seconds, size_bytes, theme_prompt,
        waveform_peaks, is_favorite, tags, private_note, listened, status,
        trashed_at, relation, replaced_by, created_at, updated_at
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
    'link_opens_count', cfg_stats.link_opens_count,
    'recent_messages', recent_msgs.items
  )
  from msg_stats, guest_stats, cfg_stats, recent_msgs;
$$;
