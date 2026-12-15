-- EmuWorld — baseline of the Supabase schema (public schema, storage buckets
-- and access rules, realtime publication), as live on 2026-12-15.
-- Generated read-only from the live catalogs with supabase/tools/extract_baseline.sql;
-- checked by supabase/test/verify.sh (same fingerprint as the live project).
-- Its version is the last migration applied before it (profile_showcase), so
-- every later change is a new file in supabase/migrations/ — see supabase/README.md.
-- Assumes what every Supabase project already has: the anon / authenticated /
-- service_role roles and their default privileges, auth.users, auth.uid(),
-- the storage schema and the supabase_realtime publication.

set check_function_bodies = off;

-- Extensions --------------------------------------------------------------

create extension if not exists pgcrypto with schema extensions;

create extension if not exists "uuid-ossp" with schema extensions;

-- Tables ------------------------------------------------------------------

create table public.activity_feed (
  id uuid default gen_random_uuid() not null,
  user_id uuid not null,
  event_type text not null,
  game_name text,
  console text,
  details text,
  created_at timestamp with time zone default now()
);

create table public.announcements (
  id uuid default gen_random_uuid() not null,
  title text not null,
  message text not null,
  type text default 'info'::text not null,
  link_url text,
  link_label text,
  min_version text,
  max_version text,
  active boolean default true,
  created_at timestamp with time zone default now() not null,
  expires_at timestamp with time zone
);

create table public.challenge_participants (
  id uuid default gen_random_uuid() not null,
  user_id uuid not null,
  challenge_id text not null,
  progress integer default 0 not null,
  completed boolean default false not null,
  completed_at timestamp with time zone,
  joined_at timestamp with time zone default now() not null
);

create table public.challenge_progress (
  user_id uuid not null,
  period_key text not null,
  challenge_id text not null,
  progress integer default 0 not null,
  goal integer not null,
  completed_at timestamp with time zone,
  updated_at timestamp with time zone default now() not null
);

create table public.community_themes (
  id uuid default gen_random_uuid() not null,
  user_id uuid not null,
  name text not null,
  description text default ''::text,
  base_theme text default 'default'::text not null,
  accent_hue integer,
  custom_css jsonb default '{}'::jsonb,
  downloads integer default 0 not null,
  created_at timestamp with time zone default now() not null
);

create table public.friendships (
  id uuid default gen_random_uuid() not null,
  requester_id uuid not null,
  addressee_id uuid not null,
  status text default 'pending'::text not null,
  created_at timestamp with time zone default now(),
  updated_at timestamp with time zone default now()
);

create table public.game_guides (
  id uuid default gen_random_uuid() not null,
  user_id uuid not null,
  game_name text not null,
  game_console text not null,
  section text not null,
  title text not null,
  content text not null,
  upvotes integer default 0 not null,
  created_at timestamp with time zone default now() not null,
  updated_at timestamp with time zone default now() not null
);

create table public.game_reviews (
  id uuid default gen_random_uuid() not null,
  user_id uuid not null,
  game_name text not null,
  game_console text not null,
  rating smallint not null,
  comment text,
  created_at timestamp with time zone default now() not null,
  updated_at timestamp with time zone default now() not null
);

create table public.guide_votes (
  id uuid default gen_random_uuid() not null,
  user_id uuid not null,
  guide_id uuid not null
);

create table public.lobbies (
  id uuid default gen_random_uuid() not null,
  host_id uuid not null,
  game_name text not null,
  game_console text not null,
  status text default 'waiting'::text not null,
  max_players integer default 2 not null,
  netplay_code text,
  created_at timestamp with time zone default now() not null,
  updated_at timestamp with time zone default now() not null
);

create table public.lobby_members (
  id uuid default gen_random_uuid() not null,
  lobby_id uuid not null,
  user_id uuid not null,
  is_ready boolean default false not null,
  joined_at timestamp with time zone default now() not null
);

create table public.lobby_messages (
  id uuid default gen_random_uuid() not null,
  lobby_id uuid not null,
  user_id uuid default auth.uid() not null,
  content text not null,
  created_at timestamp with time zone default now() not null
);

create table public.messages (
  id uuid default gen_random_uuid() not null,
  sender_id uuid not null,
  receiver_id uuid not null,
  content text not null,
  created_at timestamp with time zone default now(),
  read_at timestamp with time zone
);

create table public.playtime_emulators (
  user_id uuid not null,
  emulator_id text not null,
  seconds bigint default 0 not null,
  updated_at timestamp with time zone default now() not null
);

create table public.playtime_games (
  user_id uuid not null,
  console text not null,
  name text not null,
  seconds bigint default 0 not null,
  launches integer default 0 not null,
  last_played timestamp with time zone,
  first_played timestamp with time zone,
  favorite boolean default false not null,
  last_emulator_id text,
  updated_at timestamp with time zone default now() not null,
  rating smallint,
  notes text,
  monthly jsonb default '{}'::jsonb not null,
  active_days jsonb default '[]'::jsonb not null,
  longest_session bigint default 0 not null
);

create table public.playtime_notes (
  user_id uuid default auth.uid() not null,
  console text not null,
  name text not null,
  notes text not null,
  updated_at timestamp with time zone default now() not null
);

create table public.presence (
  user_id uuid not null,
  status text default 'online'::text not null,
  current_game text,
  current_console text,
  updated_at timestamp with time zone default now()
);

create table public.profile_showcase (
  user_id uuid not null,
  banner text,
  bio text,
  pinned_console text,
  pinned_game text,
  featured_badges text[] default '{}'::text[] not null,
  updated_at timestamp with time zone default now() not null
);

create table public.profiles (
  id uuid not null,
  updated_at timestamp with time zone,
  username text,
  avatar_url text,
  full_name text,
  public_profile boolean default false not null
);

create table public.shared_collections (
  id uuid default gen_random_uuid() not null,
  user_id uuid,
  name text not null,
  console text not null,
  links jsonb not null,
  password text,
  created_at timestamp with time zone default now()
);

create table public.shared_savestates (
  id uuid default gen_random_uuid() not null,
  sender_id uuid default auth.uid() not null,
  recipient_id uuid not null,
  console text not null,
  game_name text not null,
  core text,
  slot integer,
  label text,
  storage_path text not null,
  size_bytes bigint not null,
  thumbnail text,
  created_at timestamp with time zone default now() not null
);

create table public.user_achievements (
  user_id uuid not null,
  achievement_id text not null,
  unlocked_at timestamp with time zone default now() not null
);

create table public.versus_challenges (
  id uuid default gen_random_uuid() not null,
  challenger_id uuid not null,
  opponent_id uuid not null,
  game_name text,
  game_console text,
  challenge_type text not null,
  goal_description text not null,
  duration_days integer default 7 not null,
  challenger_progress integer default 0 not null,
  opponent_progress integer default 0 not null,
  winner_id uuid,
  status text default 'pending'::text not null,
  created_at timestamp with time zone default now() not null,
  ends_at timestamp with time zone,
  rules jsonb,
  started_at timestamp with time zone,
  finished_at timestamp with time zone
);

-- Primary keys, unique and check constraints -------------------------------

alter table only public.activity_feed add constraint activity_feed_pkey PRIMARY KEY (id);
alter table only public.activity_feed add constraint activity_feed_event_type_check CHECK ((event_type = ANY (ARRAY['game_started'::text, 'achievement_unlocked'::text, 'game_added'::text, 'game_completed'::text])));
alter table only public.announcements add constraint announcements_pkey PRIMARY KEY (id);
alter table only public.announcements add constraint announcements_type_check CHECK ((type = ANY (ARRAY['info'::text, 'warning'::text, 'critical'::text])));
alter table only public.challenge_participants add constraint challenge_participants_pkey PRIMARY KEY (id);
alter table only public.challenge_participants add constraint challenge_participants_user_id_challenge_id_key UNIQUE (user_id, challenge_id);
alter table only public.challenge_progress add constraint challenge_progress_pkey PRIMARY KEY (user_id, period_key, challenge_id);
alter table only public.challenge_progress add constraint challenge_progress_challenge_id_check CHECK ((challenge_id ~ '^(week|month)_[a-z0-9_]{1,40}$'::text));
alter table only public.challenge_progress add constraint challenge_progress_check CHECK ((progress <= goal));
alter table only public.challenge_progress add constraint challenge_progress_goal_check CHECK (((goal > 0) AND (goal <= 10000000)));
alter table only public.challenge_progress add constraint challenge_progress_period_key_check CHECK ((period_key ~ '^(J-\d{4}-\d{2}-\d{2}|S-\d{4}-W\d{2}|M-\d{4}-\d{2})$'::text));
alter table only public.challenge_progress add constraint challenge_progress_progress_check CHECK ((progress >= 0));
alter table only public.community_themes add constraint community_themes_pkey PRIMARY KEY (id);
alter table only public.friendships add constraint friendships_pkey PRIMARY KEY (id);
alter table only public.friendships add constraint friendships_requester_id_addressee_id_key UNIQUE (requester_id, addressee_id);
alter table only public.friendships add constraint friendships_status_check CHECK ((status = ANY (ARRAY['pending'::text, 'accepted'::text, 'blocked'::text])));
alter table only public.game_guides add constraint game_guides_pkey PRIMARY KEY (id);
alter table only public.game_guides add constraint game_guides_section_check CHECK ((section = ANY (ARRAY['presentation'::text, 'tips'::text, 'achievements'::text, 'secrets'::text])));
alter table only public.game_reviews add constraint game_reviews_pkey PRIMARY KEY (id);
alter table only public.game_reviews add constraint game_reviews_user_id_game_name_game_console_key UNIQUE (user_id, game_name, game_console);
alter table only public.game_reviews add constraint game_reviews_rating_check CHECK (((rating >= 1) AND (rating <= 5)));
alter table only public.guide_votes add constraint guide_votes_pkey PRIMARY KEY (id);
alter table only public.guide_votes add constraint guide_votes_user_id_guide_id_key UNIQUE (user_id, guide_id);
alter table only public.lobbies add constraint lobbies_pkey PRIMARY KEY (id);
alter table only public.lobbies add constraint lobbies_netplay_code_length CHECK (((netplay_code IS NULL) OR (char_length(netplay_code) <= 2000)));
alter table only public.lobbies add constraint lobbies_status_check CHECK ((status = ANY (ARRAY['waiting'::text, 'ready'::text, 'playing'::text, 'closed'::text])));
alter table only public.lobby_members add constraint lobby_members_pkey PRIMARY KEY (id);
alter table only public.lobby_members add constraint lobby_members_lobby_id_user_id_key UNIQUE (lobby_id, user_id);
alter table only public.lobby_messages add constraint lobby_messages_pkey PRIMARY KEY (id);
alter table only public.lobby_messages add constraint lobby_messages_content_check CHECK (((char_length(btrim(content)) >= 1) AND (char_length(btrim(content)) <= 500)));
alter table only public.messages add constraint messages_pkey PRIMARY KEY (id);
alter table only public.messages add constraint messages_content_check CHECK ((char_length(content) <= 2000));
alter table only public.messages add constraint messages_content_length CHECK ((length(content) <= 2000));
alter table only public.playtime_emulators add constraint playtime_emulators_pkey PRIMARY KEY (user_id, emulator_id);
alter table only public.playtime_games add constraint playtime_games_pkey PRIMARY KEY (user_id, console, name);
alter table only public.playtime_games add constraint longest_session_sane CHECK (((longest_session >= 0) AND (longest_session <= 3600000)));
alter table only public.playtime_games add constraint monthly_shape_sane CHECK (((jsonb_typeof(monthly) = 'object'::text) AND (jsonb_typeof(active_days) = 'array'::text) AND (jsonb_array_length(active_days) <= 400)));
alter table only public.playtime_games add constraint playtime_launches_max CHECK ((launches <= 100000));
alter table only public.playtime_games add constraint playtime_seconds_max CHECK ((seconds <= 876000));
alter table only public.playtime_games add constraint seconds_sane CHECK (((seconds >= 0) AND (seconds <= 3600000)));
alter table only public.playtime_notes add constraint playtime_notes_pkey PRIMARY KEY (user_id, console, name);
alter table only public.playtime_notes add constraint playtime_notes_notes_check CHECK ((char_length(notes) <= 5000));
alter table only public.presence add constraint presence_pkey PRIMARY KEY (user_id);
alter table only public.presence add constraint presence_status_check CHECK ((status = ANY (ARRAY['online'::text, 'playing'::text, 'offline'::text])));
alter table only public.profile_showcase add constraint profile_showcase_pkey PRIMARY KEY (user_id);
alter table only public.profile_showcase add constraint showcase_badges_max3 CHECK ((cardinality(featured_badges) <= 3));
alter table only public.profile_showcase add constraint showcase_banner_valid CHECK (((banner IS NULL) OR (banner = ANY (ARRAY['sky'::text, 'sunset'::text, 'mint'::text, 'grape'::text, 'ember'::text, 'forest'::text, 'ocean'::text, 'night'::text]))));
alter table only public.profile_showcase add constraint showcase_bio_len CHECK (((bio IS NULL) OR (char_length(bio) <= 160)));
alter table only public.profile_showcase add constraint showcase_pinned_both_or_none CHECK (((pinned_console IS NULL) = (pinned_game IS NULL)));
alter table only public.profiles add constraint profiles_pkey PRIMARY KEY (id);
alter table only public.profiles add constraint profiles_username_key UNIQUE (username);
alter table only public.profiles add constraint username_length CHECK ((char_length(username) >= 3));
alter table only public.shared_collections add constraint shared_collections_pkey PRIMARY KEY (id);
alter table only public.shared_savestates add constraint shared_savestates_pkey PRIMARY KEY (id);
alter table only public.shared_savestates add constraint shared_savestates_storage_path_key UNIQUE (storage_path);
alter table only public.shared_savestates add constraint shared_savestates_check CHECK ((sender_id <> recipient_id));
alter table only public.shared_savestates add constraint shared_savestates_check1 CHECK ((storage_path ~~ ((sender_id)::text || '/%'::text)));
alter table only public.shared_savestates add constraint shared_savestates_console_check CHECK ((char_length(console) <= 100));
alter table only public.shared_savestates add constraint shared_savestates_core_check CHECK (((core IS NULL) OR (char_length(core) <= 100)));
alter table only public.shared_savestates add constraint shared_savestates_game_name_check CHECK ((char_length(game_name) <= 300));
alter table only public.shared_savestates add constraint shared_savestates_label_check CHECK (((label IS NULL) OR (char_length(label) <= 80)));
alter table only public.shared_savestates add constraint shared_savestates_size_bytes_check CHECK (((size_bytes > 0) AND (size_bytes <= 33554432)));
alter table only public.shared_savestates add constraint shared_savestates_slot_check CHECK (((slot IS NULL) OR ((slot >= 0) AND (slot <= 999))));
alter table only public.shared_savestates add constraint shared_savestates_thumbnail_check CHECK (((thumbnail IS NULL) OR ((thumbnail ~~ 'data:image/jpeg;base64,%'::text) AND (char_length(thumbnail) <= 60000))));
alter table only public.user_achievements add constraint user_achievements_pkey PRIMARY KEY (user_id, achievement_id);
alter table only public.versus_challenges add constraint versus_challenges_pkey PRIMARY KEY (id);
alter table only public.versus_challenges add constraint versus_challenges_challenge_type_check CHECK ((challenge_type = ANY (ARRAY['playtime'::text, 'launches'::text, 'streak'::text])));
alter table only public.versus_challenges add constraint versus_challenges_status_check CHECK ((status = ANY (ARRAY['pending'::text, 'active'::text, 'completed'::text, 'declined'::text])));

-- Foreign keys ------------------------------------------------------------

alter table only public.activity_feed add constraint activity_feed_user_id_fkey FOREIGN KEY (user_id) REFERENCES auth.users(id) ON DELETE CASCADE;
alter table only public.challenge_progress add constraint challenge_progress_user_id_fkey FOREIGN KEY (user_id) REFERENCES auth.users(id) ON DELETE CASCADE;
alter table only public.friendships add constraint friendships_addressee_id_fkey FOREIGN KEY (addressee_id) REFERENCES auth.users(id) ON DELETE CASCADE;
alter table only public.friendships add constraint friendships_requester_id_fkey FOREIGN KEY (requester_id) REFERENCES auth.users(id) ON DELETE CASCADE;
alter table only public.guide_votes add constraint guide_votes_guide_id_fkey FOREIGN KEY (guide_id) REFERENCES public.game_guides(id) ON DELETE CASCADE;
alter table only public.lobby_members add constraint lobby_members_lobby_id_fkey FOREIGN KEY (lobby_id) REFERENCES public.lobbies(id) ON DELETE CASCADE;
alter table only public.lobby_messages add constraint lobby_messages_lobby_id_fkey FOREIGN KEY (lobby_id) REFERENCES public.lobbies(id) ON DELETE CASCADE;
alter table only public.lobby_messages add constraint lobby_messages_user_id_fkey FOREIGN KEY (user_id) REFERENCES auth.users(id) ON DELETE CASCADE;
alter table only public.messages add constraint messages_receiver_id_fkey FOREIGN KEY (receiver_id) REFERENCES auth.users(id) ON DELETE CASCADE;
alter table only public.messages add constraint messages_sender_id_fkey FOREIGN KEY (sender_id) REFERENCES auth.users(id) ON DELETE CASCADE;
alter table only public.playtime_emulators add constraint playtime_emulators_user_id_fkey FOREIGN KEY (user_id) REFERENCES auth.users(id) ON DELETE CASCADE;
alter table only public.playtime_games add constraint playtime_games_user_id_fkey FOREIGN KEY (user_id) REFERENCES auth.users(id) ON DELETE CASCADE;
alter table only public.playtime_notes add constraint playtime_notes_user_id_fkey FOREIGN KEY (user_id) REFERENCES auth.users(id) ON DELETE CASCADE;
alter table only public.presence add constraint presence_user_id_fkey FOREIGN KEY (user_id) REFERENCES auth.users(id) ON DELETE CASCADE;
alter table only public.profile_showcase add constraint profile_showcase_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.profiles(id) ON DELETE CASCADE;
alter table only public.profiles add constraint profiles_id_fkey FOREIGN KEY (id) REFERENCES auth.users(id) ON DELETE CASCADE;
alter table only public.shared_collections add constraint shared_collections_user_id_fkey FOREIGN KEY (user_id) REFERENCES auth.users(id);
alter table only public.shared_savestates add constraint shared_savestates_recipient_id_fkey FOREIGN KEY (recipient_id) REFERENCES auth.users(id) ON DELETE CASCADE;
alter table only public.shared_savestates add constraint shared_savestates_sender_id_fkey FOREIGN KEY (sender_id) REFERENCES auth.users(id) ON DELETE CASCADE;
alter table only public.user_achievements add constraint user_achievements_user_id_fkey FOREIGN KEY (user_id) REFERENCES auth.users(id) ON DELETE CASCADE;

-- Indexes -----------------------------------------------------------------

CREATE INDEX challenge_progress_period ON public.challenge_progress USING btree (period_key, challenge_id);
CREATE INDEX idx_activity_feed_created ON public.activity_feed USING btree (created_at DESC);
CREATE INDEX idx_activity_feed_user ON public.activity_feed USING btree (user_id, created_at DESC);
CREATE INDEX idx_challenge_participants_challenge ON public.challenge_participants USING btree (challenge_id);
CREATE INDEX idx_challenge_participants_user ON public.challenge_participants USING btree (user_id);
CREATE INDEX idx_community_themes_downloads ON public.community_themes USING btree (downloads DESC);
CREATE INDEX idx_community_themes_user ON public.community_themes USING btree (user_id);
CREATE INDEX idx_friendships_addressee ON public.friendships USING btree (addressee_id, status);
CREATE INDEX idx_friendships_requester ON public.friendships USING btree (requester_id, status);
CREATE INDEX idx_game_guides_game ON public.game_guides USING btree (game_name, game_console);
CREATE INDEX idx_game_guides_section ON public.game_guides USING btree (section);
CREATE INDEX idx_guide_votes_guide ON public.guide_votes USING btree (guide_id);
CREATE INDEX idx_lobbies_host ON public.lobbies USING btree (host_id);
CREATE INDEX idx_lobbies_status ON public.lobbies USING btree (status);
CREATE INDEX idx_lobby_members_lobby ON public.lobby_members USING btree (lobby_id);
CREATE INDEX idx_lobby_members_user ON public.lobby_members USING btree (user_id);
CREATE INDEX idx_lobby_messages_lobby ON public.lobby_messages USING btree (lobby_id, created_at);
CREATE INDEX idx_lobby_messages_user ON public.lobby_messages USING btree (user_id);
CREATE INDEX idx_messages_conversation ON public.messages USING btree (sender_id, receiver_id, created_at DESC);
CREATE INDEX idx_messages_receiver_unread ON public.messages USING btree (receiver_id, read_at) WHERE (read_at IS NULL);
CREATE INDEX idx_shared_savestates_recipient ON public.shared_savestates USING btree (recipient_id, created_at DESC);
CREATE INDEX idx_user_achievements_achievement ON public.user_achievements USING btree (achievement_id);
CREATE INDEX idx_user_achievements_user ON public.user_achievements USING btree (user_id);
CREATE INDEX idx_versus_challenger ON public.versus_challenges USING btree (challenger_id);
CREATE INDEX idx_versus_opponent ON public.versus_challenges USING btree (opponent_id);
CREATE INDEX idx_versus_status ON public.versus_challenges USING btree (status);
CREATE INDEX playtime_emulators_user_idx ON public.playtime_emulators USING btree (user_id);
CREATE INDEX playtime_games_public_seconds_idx ON public.playtime_games USING btree (seconds DESC);
CREATE INDEX playtime_games_user_idx ON public.playtime_games USING btree (user_id);

-- Functions ---------------------------------------------------------------
-- increment_theme_downloads, set_updated_at and update_updated_at were first
-- written with Windows line endings, which Postgres kept in their bodies:
-- they are spelled with E'...\r\n...' so the bodies stay byte-identical
-- whatever line endings this file gets.

CREATE OR REPLACE FUNCTION public.challenge_period_start(key text)
 RETURNS timestamp with time zone
 LANGUAGE sql
 STABLE
 SET search_path TO ''
AS $function$
  select case left(key, 1)
    when 'J' then to_date(substr(key, 3), 'YYYY-MM-DD')::timestamptz
    when 'S' then to_date(substr(key, 3, 4) || substr(key, 9, 2), 'IYYYIW')::timestamptz
    when 'M' then to_date(substr(key, 3) || '-01', 'YYYY-MM-DD')::timestamptz
  end
$function$;

CREATE OR REPLACE FUNCTION public.challenge_progress_guard()
 RETURNS trigger
 LANGUAGE plpgsql
 SET search_path TO ''
AS $function$
declare
  elapsed numeric := extract(epoch from (now() - public.challenge_period_start(new.period_key))) + 86400;
begin
  if tg_op = 'UPDATE' then
    if new.progress < old.progress then
      new.progress := old.progress;
    end if;
    new.goal := old.goal;
    if old.completed_at is not null then
      new.completed_at := old.completed_at;
    end if;
  end if;
  if elapsed < 0 or new.progress > elapsed then
    raise exception 'challenge progress % not possible for %', new.progress, new.period_key;
  end if;
  if new.progress >= new.goal and new.completed_at is null then
    new.completed_at := now();
  end if;
  new.updated_at := now();
  return new;
end;
$function$;

CREATE OR REPLACE FUNCTION public.close_versus(versus_id uuid)
 RETURNS public.versus_challenges
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
declare
  v public.versus_challenges;
begin
  select * into v from public.versus_challenges where id = versus_id for update;
  if not found or (select auth.uid()) not in (v.challenger_id, v.opponent_id) then
    raise exception 'versus not found';
  end if;
  if v.status <> 'active' or v.ends_at is null or now() < v.ends_at then
    return v;
  end if;
  perform set_config('emuworld.closing', 'on', true);
  update public.versus_challenges
     set status = 'completed',
         finished_at = now(),
         winner_id = case
           when v.challenger_progress > v.opponent_progress then v.challenger_id
           when v.opponent_progress > v.challenger_progress then v.opponent_id
         end
   where id = versus_id
  returning * into v;
  perform set_config('emuworld.closing', 'off', true);
  return v;
end;
$function$;

CREATE OR REPLACE FUNCTION public.increment_theme_downloads(theme_id uuid)
 RETURNS void
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO 'public'
AS E'\r\nBEGIN\r\n  UPDATE community_themes SET downloads = downloads + 1 WHERE id = theme_id;\r\nEND;\r\n';

CREATE OR REPLACE FUNCTION public.playtime_games_keep_notes_private()
 RETURNS trigger
 LANGUAGE plpgsql
 SET search_path TO 'public'
AS $function$
BEGIN
  IF NEW.notes IS NOT NULL AND btrim(NEW.notes) <> '' THEN
    INSERT INTO public.playtime_notes (user_id, console, name, notes, updated_at)
    VALUES (NEW.user_id, NEW.console, NEW.name, left(NEW.notes, 5000), now())
    ON CONFLICT (user_id, console, name) DO UPDATE SET notes = EXCLUDED.notes, updated_at = now();
  END IF;
  NEW.notes := NULL;
  RETURN NEW;
END $function$;

CREATE OR REPLACE FUNCTION public.set_updated_at()
 RETURNS trigger
 LANGUAGE plpgsql
 SET search_path TO 'public'
AS E'\r\nbegin\r\n  new.updated_at = now();\r\n  return new;\r\nend;\r\n';

CREATE OR REPLACE FUNCTION public.update_updated_at()
 RETURNS trigger
 LANGUAGE plpgsql
 SET search_path TO 'public'
AS E'\r\nBEGIN\r\n  NEW.updated_at = now();\r\n  RETURN NEW;\r\nEND;\r\n';

CREATE OR REPLACE FUNCTION public.versus_guard()
 RETURNS trigger
 LANGUAGE plpgsql
 SET search_path TO ''
AS $function$
declare
  me uuid := (select auth.uid());
  closing boolean := coalesce(current_setting('emuworld.closing', true), '') = 'on';
begin
  if closing or me is null then
    return new;
  end if;
  new.challenger_id := old.challenger_id;
  new.opponent_id := old.opponent_id;
  new.challenge_type := old.challenge_type;
  new.rules := old.rules;
  new.duration_days := old.duration_days;
  new.created_at := old.created_at;
  new.winner_id := old.winner_id;
  new.finished_at := old.finished_at;
  if new.status = 'completed' and old.status <> 'completed' then
    raise exception 'a versus is closed by close_versus()';
  end if;
  if new.status is distinct from old.status then
    if not (old.status = 'pending' and me = old.opponent_id and new.status in ('active', 'declined')) then
      raise exception 'status change not allowed';
    end if;
    if new.status = 'active' then
      new.started_at := now();
      new.ends_at := now() + make_interval(days => greatest(1, least(old.duration_days, 31)));
    end if;
  else
    new.started_at := old.started_at;
    new.ends_at := old.ends_at;
  end if;
  if me = old.challenger_id then
    new.opponent_progress := old.opponent_progress;
    new.challenger_progress := greatest(old.challenger_progress, new.challenger_progress);
  elsif me = old.opponent_id then
    new.challenger_progress := old.challenger_progress;
    new.opponent_progress := greatest(old.opponent_progress, new.opponent_progress);
  else
    raise exception 'not a participant';
  end if;
  if old.status <> 'active' then
    new.challenger_progress := old.challenger_progress;
    new.opponent_progress := old.opponent_progress;
  elsif new.started_at is not null and greatest(new.challenger_progress, new.opponent_progress)
      > extract(epoch from (now() - new.started_at)) + 60 then
    raise exception 'versus progress not possible';
  end if;
  return new;
end;
$function$;

-- Views -------------------------------------------------------------------

create or replace view public.achievement_rarity with (security_invoker=true) as
 SELECT achievement_id,
    count(DISTINCT user_id) AS unlock_count,
    LEAST((100)::numeric, round((((count(DISTINCT user_id))::numeric / (GREATEST(( SELECT count(*) AS count
           FROM public.profiles), (1)::bigint))::numeric) * (100)::numeric), 1)) AS unlock_percent
   FROM public.user_achievements
  GROUP BY achievement_id;

create or replace view public.playtime_leaderboard with (security_invoker=true) as
 SELECT p.id AS user_id,
    p.username,
    p.avatar_url,
    (COALESCE(sum(g.seconds), (0)::numeric))::bigint AS total_seconds,
    (COALESCE(sum(g.launches), (0)::bigint))::integer AS total_launches,
    (count(DISTINCT ((g.console || '::'::text) || g.name)))::integer AS games_played
   FROM (public.profiles p
     LEFT JOIN public.playtime_games g ON ((g.user_id = p.id)))
  WHERE (p.public_profile = true)
  GROUP BY p.id, p.username, p.avatar_url;

-- Triggers ----------------------------------------------------------------

CREATE TRIGGER challenge_progress_guard BEFORE INSERT OR UPDATE ON public.challenge_progress FOR EACH ROW EXECUTE FUNCTION public.challenge_progress_guard();
CREATE TRIGGER friendships_updated_at BEFORE UPDATE ON public.friendships FOR EACH ROW EXECUTE FUNCTION public.update_updated_at();
CREATE TRIGGER playtime_emulators_touch BEFORE UPDATE ON public.playtime_emulators FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();
CREATE TRIGGER playtime_games_keep_notes_private BEFORE INSERT OR UPDATE ON public.playtime_games FOR EACH ROW EXECUTE FUNCTION public.playtime_games_keep_notes_private();
CREATE TRIGGER playtime_games_touch BEFORE UPDATE ON public.playtime_games FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();
CREATE TRIGGER presence_updated_at BEFORE UPDATE ON public.presence FOR EACH ROW EXECUTE FUNCTION public.update_updated_at();
CREATE TRIGGER versus_guard BEFORE UPDATE ON public.versus_challenges FOR EACH ROW EXECUTE FUNCTION public.versus_guard();

-- Schema private: helpers the lobby access rules call -------------------
-- (SECURITY DEFINER, so a rule can look at lobbies / friendships without
-- recursing into their own access rules). Only authenticated may use them.
-- Their bodies were written with Windows line endings too: see Functions.

create schema if not exists private;
grant usage on schema private to authenticated;

CREATE OR REPLACE FUNCTION private.are_friends(p_a uuid, p_b uuid)
 RETURNS boolean
 LANGUAGE sql
 STABLE SECURITY DEFINER
 SET search_path TO 'public'
AS E'\r\n  SELECT EXISTS (\r\n    SELECT 1 FROM public.friendships\r\n    WHERE status = ''accepted''\r\n      AND ((requester_id = p_a AND addressee_id = p_b) OR (requester_id = p_b AND addressee_id = p_a))\r\n  );\r\n';

CREATE OR REPLACE FUNCTION private.is_lobby_host(p_lobby uuid, p_user uuid)
 RETURNS boolean
 LANGUAGE sql
 STABLE SECURITY DEFINER
 SET search_path TO 'public'
AS E'\r\n  SELECT EXISTS (SELECT 1 FROM public.lobbies WHERE id = p_lobby AND host_id = p_user);\r\n';

CREATE OR REPLACE FUNCTION private.is_lobby_member(p_lobby uuid, p_user uuid)
 RETURNS boolean
 LANGUAGE sql
 STABLE SECURITY DEFINER
 SET search_path TO 'public'
AS E'\r\n  SELECT EXISTS (SELECT 1 FROM public.lobby_members WHERE lobby_id = p_lobby AND user_id = p_user);\r\n';

revoke all on function private.are_friends(uuid, uuid) from public, anon, authenticated, service_role;
revoke all on function private.is_lobby_host(uuid, uuid) from public, anon, authenticated, service_role;
revoke all on function private.is_lobby_member(uuid, uuid) from public, anon, authenticated, service_role;
grant execute on function private.are_friends(uuid, uuid) to authenticated;
grant execute on function private.is_lobby_host(uuid, uuid) to authenticated;
grant execute on function private.is_lobby_member(uuid, uuid) to authenticated;

-- Row level security ------------------------------------------------------

alter table public.activity_feed enable row level security;
alter table public.announcements enable row level security;
alter table public.challenge_participants enable row level security;
alter table public.challenge_progress enable row level security;
alter table public.community_themes enable row level security;
alter table public.friendships enable row level security;
alter table public.game_guides enable row level security;
alter table public.game_reviews enable row level security;
alter table public.guide_votes enable row level security;
alter table public.lobbies enable row level security;
alter table public.lobby_members enable row level security;
alter table public.lobby_messages enable row level security;
alter table public.messages enable row level security;
alter table public.playtime_emulators enable row level security;
alter table public.playtime_games enable row level security;
alter table public.playtime_notes enable row level security;
alter table public.presence enable row level security;
alter table public.profile_showcase enable row level security;
alter table public.profiles enable row level security;
alter table public.shared_collections enable row level security;
alter table public.shared_savestates enable row level security;
alter table public.user_achievements enable row level security;
alter table public.versus_challenges enable row level security;

-- Access rules (public) ---------------------------------------------------

create policy "Authenticated can view activity" on public.activity_feed
  as permissive for select to public
  using (((auth.uid() IS NOT NULL) AND ((auth.uid() = user_id) OR (EXISTS ( SELECT 1
   FROM public.friendships
  WHERE ((friendships.status = 'accepted'::text) AND (((friendships.requester_id = auth.uid()) AND (friendships.addressee_id = activity_feed.user_id)) OR ((friendships.requester_id = activity_feed.user_id) AND (friendships.addressee_id = auth.uid())))))))));
create policy "Users can delete own activity" on public.activity_feed
  as permissive for delete to public
  using ((auth.uid() = user_id));
create policy "Users can insert own activity" on public.activity_feed
  as permissive for insert to public
  with check ((auth.uid() = user_id));
create policy "Authenticated read announcements" on public.announcements
  as permissive for select to public
  using (((auth.uid() IS NOT NULL) AND (active = true)));
create policy "Participants are public" on public.challenge_participants
  as permissive for select to public
  using (true);
create policy "Users join challenges" on public.challenge_participants
  as permissive for insert to public
  with check ((auth.uid() = user_id));
create policy "Users leave challenges" on public.challenge_participants
  as permissive for delete to public
  using ((auth.uid() = user_id));
create policy "Users update own progress" on public.challenge_participants
  as permissive for update to public
  using ((auth.uid() = user_id));
create policy "Progress visible to self and friends" on public.challenge_progress
  as permissive for select to authenticated
  using (((( SELECT auth.uid() AS uid) = user_id) OR (EXISTS ( SELECT 1
   FROM public.friendships f
  WHERE ((f.status = 'accepted'::text) AND (((f.requester_id = ( SELECT auth.uid() AS uid)) AND (f.addressee_id = challenge_progress.user_id)) OR ((f.addressee_id = ( SELECT auth.uid() AS uid)) AND (f.requester_id = challenge_progress.user_id))))))));
create policy "Users insert own progress" on public.challenge_progress
  as permissive for insert to authenticated
  with check ((( SELECT auth.uid() AS uid) = user_id));
create policy "Users update own progress" on public.challenge_progress
  as permissive for update to authenticated
  using ((( SELECT auth.uid() AS uid) = user_id))
  with check ((( SELECT auth.uid() AS uid) = user_id));
create policy "Themes are public" on public.community_themes
  as permissive for select to public
  using (true);
create policy "Users create themes" on public.community_themes
  as permissive for insert to public
  with check ((auth.uid() = user_id));
create policy "Users delete own themes" on public.community_themes
  as permissive for delete to public
  using ((auth.uid() = user_id));
create policy "Addressee answers a friend request" on public.friendships
  as permissive for update to authenticated
  using ((auth.uid() = addressee_id))
  with check (((auth.uid() = addressee_id) AND (status = ANY (ARRAY['accepted'::text, 'blocked'::text]))));
create policy "Users can delete own friendships" on public.friendships
  as permissive for delete to public
  using (((auth.uid() = requester_id) OR (auth.uid() = addressee_id)));
create policy "Users can send friend requests" on public.friendships
  as permissive for insert to public
  with check (((auth.uid() = requester_id) AND (status = 'pending'::text)));
create policy "Users can view own friendships" on public.friendships
  as permissive for select to public
  using (((auth.uid() = requester_id) OR (auth.uid() = addressee_id)));
create policy "Guides are public" on public.game_guides
  as permissive for select to public
  using (true);
create policy "Users delete own guides" on public.game_guides
  as permissive for delete to public
  using ((auth.uid() = user_id));
create policy "Users edit own guides" on public.game_guides
  as permissive for update to public
  using ((auth.uid() = user_id));
create policy "Users write guides" on public.game_guides
  as permissive for insert to public
  with check ((auth.uid() = user_id));
create policy "Reviews are public" on public.game_reviews
  as permissive for select to public
  using (true);
create policy "Users can delete own reviews" on public.game_reviews
  as permissive for delete to public
  using ((auth.uid() = user_id));
create policy "Users can insert own reviews" on public.game_reviews
  as permissive for insert to public
  with check ((auth.uid() = user_id));
create policy "Users can update own reviews" on public.game_reviews
  as permissive for update to public
  using ((auth.uid() = user_id));
create policy "Users unvote" on public.guide_votes
  as permissive for delete to public
  using ((auth.uid() = user_id));
create policy "Users vote" on public.guide_votes
  as permissive for insert to public
  with check ((auth.uid() = user_id));
create policy "Votes are public" on public.guide_votes
  as permissive for select to public
  using (true);
create policy "Host and members view the lobby" on public.lobbies
  as permissive for select to authenticated
  using (((host_id = auth.uid()) OR private.is_lobby_member(id, auth.uid())));
create policy "Host deletes the lobby" on public.lobbies
  as permissive for delete to authenticated
  using ((host_id = auth.uid()));
create policy "Host updates the lobby" on public.lobbies
  as permissive for update to authenticated
  using ((host_id = auth.uid()))
  with check ((host_id = auth.uid()));
create policy "Users create their own lobby" on public.lobbies
  as permissive for insert to authenticated
  with check ((host_id = auth.uid()));
create policy "Host adds itself or invites a friend" on public.lobby_members
  as permissive for insert to authenticated
  with check ((private.is_lobby_host(lobby_id, auth.uid()) AND ((user_id = auth.uid()) OR (private.are_friends(auth.uid(), user_id) AND (is_ready = false)))));
create policy "Lobby people view its members" on public.lobby_members
  as permissive for select to authenticated
  using (((user_id = auth.uid()) OR private.is_lobby_member(lobby_id, auth.uid()) OR private.is_lobby_host(lobby_id, auth.uid())));
create policy "Members leave, host removes members" on public.lobby_members
  as permissive for delete to authenticated
  using (((user_id = auth.uid()) OR private.is_lobby_host(lobby_id, auth.uid())));
create policy "Members update their own row" on public.lobby_members
  as permissive for update to authenticated
  using ((user_id = auth.uid()))
  with check ((user_id = auth.uid()));
create policy "Lobby people read its chat" on public.lobby_messages
  as permissive for select to authenticated
  using ((( SELECT private.is_lobby_member(lobby_messages.lobby_id, auth.uid()) AS is_lobby_member) OR ( SELECT private.is_lobby_host(lobby_messages.lobby_id, auth.uid()) AS is_lobby_host)));
create policy "Lobby people write in its chat" on public.lobby_messages
  as permissive for insert to authenticated
  with check (((user_id = ( SELECT auth.uid() AS uid)) AND (( SELECT private.is_lobby_member(lobby_messages.lobby_id, auth.uid()) AS is_lobby_member) OR ( SELECT private.is_lobby_host(lobby_messages.lobby_id, auth.uid()) AS is_lobby_host))));
create policy "Users can mark messages as read" on public.messages
  as permissive for update to public
  using ((auth.uid() = receiver_id));
create policy "Users can send messages to friends only" on public.messages
  as permissive for insert to public
  with check (((auth.uid() = sender_id) AND (EXISTS ( SELECT 1
   FROM public.friendships
  WHERE ((friendships.status = 'accepted'::text) AND (((friendships.requester_id = auth.uid()) AND (friendships.addressee_id = messages.receiver_id)) OR ((friendships.addressee_id = auth.uid()) AND (friendships.requester_id = messages.receiver_id))))))));
create policy "Users can view own messages" on public.messages
  as permissive for select to public
  using (((auth.uid() = sender_id) OR (auth.uid() = receiver_id)));
create policy playtime_emulators_owner_rw on public.playtime_emulators
  as permissive for all to public
  using ((auth.uid() = user_id))
  with check ((auth.uid() = user_id));
create policy playtime_emulators_public_read on public.playtime_emulators
  as permissive for select to public
  using ((EXISTS ( SELECT 1
   FROM public.profiles p
  WHERE ((p.id = playtime_emulators.user_id) AND (p.public_profile = true)))));
create policy playtime_games_owner_rw on public.playtime_games
  as permissive for all to public
  using ((auth.uid() = user_id))
  with check ((auth.uid() = user_id));
create policy playtime_games_public_read on public.playtime_games
  as permissive for select to public
  using ((EXISTS ( SELECT 1
   FROM public.profiles p
  WHERE ((p.id = playtime_games.user_id) AND (p.public_profile = true)))));
create policy "Owner manages own notes" on public.playtime_notes
  as permissive for all to authenticated
  using ((user_id = auth.uid()))
  with check ((user_id = auth.uid()));
create policy "Presence visible by authenticated users" on public.presence
  as permissive for select to public
  using ((auth.role() = 'authenticated'::text));
create policy "Users can update own presence" on public.presence
  as permissive for insert to public
  with check ((auth.uid() = user_id));
create policy "Users can upsert own presence" on public.presence
  as permissive for update to public
  using ((auth.uid() = user_id));
create policy showcase_delete on public.profile_showcase
  as permissive for delete to authenticated
  using ((( SELECT auth.uid() AS uid) = user_id));
create policy showcase_insert on public.profile_showcase
  as permissive for insert to authenticated
  with check (((( SELECT auth.uid() AS uid) = user_id) AND (featured_badges <@ COALESCE(( SELECT array_agg(ua.achievement_id) AS array_agg
   FROM public.user_achievements ua
  WHERE (ua.user_id = ( SELECT auth.uid() AS uid))), '{}'::text[]))));
create policy showcase_read on public.profile_showcase
  as permissive for select to anon, authenticated
  using (((( SELECT auth.uid() AS uid) = user_id) OR (EXISTS ( SELECT 1
   FROM public.profiles p
  WHERE ((p.id = profile_showcase.user_id) AND p.public_profile))) OR (EXISTS ( SELECT 1
   FROM public.friendships f
  WHERE ((f.status = 'accepted'::text) AND (((f.requester_id = ( SELECT auth.uid() AS uid)) AND (f.addressee_id = profile_showcase.user_id)) OR ((f.addressee_id = ( SELECT auth.uid() AS uid)) AND (f.requester_id = profile_showcase.user_id))))))));
create policy showcase_update on public.profile_showcase
  as permissive for update to authenticated
  using ((( SELECT auth.uid() AS uid) = user_id))
  with check (((( SELECT auth.uid() AS uid) = user_id) AND (featured_badges <@ COALESCE(( SELECT array_agg(ua.achievement_id) AS array_agg
   FROM public.user_achievements ua
  WHERE (ua.user_id = ( SELECT auth.uid() AS uid))), '{}'::text[]))));
create policy "Profiles are viewable by everyone" on public.profiles
  as permissive for select to public
  using (true);
create policy profiles_owner_insert on public.profiles
  as permissive for insert to public
  with check ((auth.uid() = id));
create policy profiles_owner_update on public.profiles
  as permissive for update to public
  using ((auth.uid() = id))
  with check ((auth.uid() = id));
create policy "Anyone can read" on public.shared_collections
  as permissive for select to public
  using (true);
create policy "Users can insert own" on public.shared_collections
  as permissive for insert to public
  with check ((auth.uid() = user_id));
create policy "Sender and recipient can view shared states" on public.shared_savestates
  as permissive for select to public
  using (((auth.uid() = sender_id) OR (auth.uid() = recipient_id)));
create policy "Sender or recipient can delete shared states" on public.shared_savestates
  as permissive for delete to public
  using (((auth.uid() = sender_id) OR (auth.uid() = recipient_id)));
create policy "Users share states with accepted friends" on public.shared_savestates
  as permissive for insert to public
  with check (((auth.uid() = sender_id) AND (EXISTS ( SELECT 1
   FROM public.friendships f
  WHERE ((f.status = 'accepted'::text) AND (((f.requester_id = shared_savestates.sender_id) AND (f.addressee_id = shared_savestates.recipient_id)) OR ((f.requester_id = shared_savestates.recipient_id) AND (f.addressee_id = shared_savestates.sender_id))))))));
create policy "Authenticated can read achievements" on public.user_achievements
  as permissive for select to public
  using ((auth.uid() IS NOT NULL));
create policy "Users can insert their own" on public.user_achievements
  as permissive for insert to public
  with check ((auth.uid() = user_id));
create policy "Users can update their own" on public.user_achievements
  as permissive for update to public
  using ((auth.uid() = user_id));
create policy "Challenger deletes versus" on public.versus_challenges
  as permissive for delete to public
  using ((auth.uid() = challenger_id));
create policy "Participants update versus" on public.versus_challenges
  as permissive for update to public
  using (((auth.uid() = challenger_id) OR (auth.uid() = opponent_id)));
create policy "Users create versus with friends only" on public.versus_challenges
  as permissive for insert to public
  with check (((auth.uid() = challenger_id) AND (EXISTS ( SELECT 1
   FROM public.friendships
  WHERE ((friendships.status = 'accepted'::text) AND (((friendships.requester_id = auth.uid()) AND (friendships.addressee_id = versus_challenges.opponent_id)) OR ((friendships.addressee_id = auth.uid()) AND (friendships.requester_id = versus_challenges.opponent_id))))))));
create policy "Versus visible by participants" on public.versus_challenges
  as permissive for select to public
  using (((auth.uid() = challenger_id) OR (auth.uid() = opponent_id)));

-- Privileges --------------------------------------------------------------
-- Supabase grants ALL on new public tables and EXECUTE on new public
-- functions to anon, authenticated and service_role; these are the places
-- where EmuWorld narrowed that down.

revoke update on public.friendships from anon;
revoke update on public.friendships from authenticated;
revoke update on public.lobby_members from anon;
revoke update on public.lobby_members from authenticated;
revoke delete, insert, maintain, references, select, trigger, truncate, update on public.lobby_messages from anon;
revoke delete, maintain, references, trigger, truncate, update on public.lobby_messages from authenticated;
revoke update on public.messages from anon;
revoke update on public.messages from authenticated;
revoke delete, insert, maintain, references, select, trigger, truncate, update on public.playtime_notes from anon;
grant update (status) on public.friendships to authenticated;
grant update (is_ready) on public.lobby_members to authenticated;
grant update (read_at) on public.messages to authenticated;
revoke execute on function public.close_versus(versus_id uuid) from anon;
revoke execute on function public.close_versus(versus_id uuid) from public;
revoke execute on function public.increment_theme_downloads(theme_id uuid) from anon;
revoke execute on function public.increment_theme_downloads(theme_id uuid) from public;

-- Storage -----------------------------------------------------------------

insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types) values ('avatars', 'avatars', true, 5242880, '{image/png,image/jpeg,image/webp,image/gif}'::text[]) on conflict (id) do nothing;
insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types) values ('chat-images', 'chat-images', true, 5242880, '{image/png,image/jpeg,image/webp,image/gif}'::text[]) on conflict (id) do nothing;
insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types) values ('savestates', 'savestates', false, 33554432, null) on conflict (id) do nothing;

create policy "Anyone can view chat images" on storage.objects
  as permissive for select to public
  using ((bucket_id = 'chat-images'::text));
create policy "Avatar Public Access" on storage.objects
  as permissive for select to public
  using ((bucket_id = 'avatars'::text));
create policy "Avatar User Update" on storage.objects
  as permissive for update to public
  using (((bucket_id = 'avatars'::text) AND (auth.uid() = owner)));
create policy "Avatar User Upload" on storage.objects
  as permissive for insert to public
  with check (((bucket_id = 'avatars'::text) AND (auth.uid() = owner)));
create policy "Sender and recipient delete shared save states" on storage.objects
  as permissive for delete to public
  using (((bucket_id = 'savestates'::text) AND (((auth.uid())::text = (storage.foldername(name))[1]) OR (EXISTS ( SELECT 1
   FROM public.shared_savestates s
  WHERE ((s.storage_path = objects.name) AND (s.recipient_id = auth.uid())))))));
create policy "Sender and recipient read shared save states" on storage.objects
  as permissive for select to public
  using (((bucket_id = 'savestates'::text) AND (((auth.uid())::text = (storage.foldername(name))[1]) OR (EXISTS ( SELECT 1
   FROM public.shared_savestates s
  WHERE ((s.storage_path = objects.name) AND (s.recipient_id = auth.uid())))))));
create policy "Users can delete own chat images" on storage.objects
  as permissive for delete to public
  using (((bucket_id = 'chat-images'::text) AND ((auth.uid())::text = (storage.foldername(name))[2])));
create policy "Users can upload chat images" on storage.objects
  as permissive for insert to public
  with check (((bucket_id = 'chat-images'::text) AND ((auth.uid())::text = (storage.foldername(name))[2])));
create policy "Users upload save states to own folder" on storage.objects
  as permissive for insert to public
  with check (((bucket_id = 'savestates'::text) AND ((auth.uid())::text = (storage.foldername(name))[1])));

-- Realtime ----------------------------------------------------------------

alter publication supabase_realtime add table public.activity_feed, public.friendships, public.lobbies, public.lobby_members, public.lobby_messages, public.messages, public.presence, public.profiles;
