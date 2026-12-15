-- ============================================
-- EmuWorld — Profil personnalisable : table profile_showcase + règles d'accès
-- Exécuter dans Supabase SQL Editor, ou comme migration (rejouable sans risque)
-- ============================================
-- Une ligne par joueur : bannière (8 styles prédéfinis), bio (160 car. max),
-- jeu épinglé (console + nom, les deux ou aucun), 3 badges mis en avant max.
--   • lecture : le propriétaire, ses amis acceptés, ou tout le monde si
--     profiles.public_profile est vrai (un profil privé reste privé) ;
--   • écriture : uniquement le propriétaire ;
--   • les badges mis en avant doivent être déjà débloqués (user_achievements).
-- Les règles de « profiles » ne sont pas touchées.

create table if not exists public.profile_showcase (
  user_id         uuid primary key references public.profiles(id) on delete cascade,
  banner          text,
  bio             text,
  pinned_console  text,
  pinned_game     text,
  featured_badges text[] not null default '{}',
  updated_at      timestamptz not null default now(),
  constraint showcase_banner_valid check (
    banner is null or banner in ('sky','sunset','mint','grape','ember','forest','ocean','night')
  ),
  constraint showcase_bio_len check (bio is null or char_length(bio) <= 160),
  constraint showcase_pinned_both_or_none check ((pinned_console is null) = (pinned_game is null)),
  constraint showcase_badges_max3 check (cardinality(featured_badges) <= 3)
);

alter table public.profile_showcase enable row level security;

-- Lecture : moi, un profil public, ou un ami accepté.
drop policy if exists showcase_read on public.profile_showcase;
create policy showcase_read on public.profile_showcase
  for select to authenticated, anon
  using (
    (select auth.uid()) = user_id
    or exists (
      select 1 from public.profiles p
      where p.id = profile_showcase.user_id and p.public_profile
    )
    or exists (
      select 1 from public.friendships f
      where f.status = 'accepted'
        and (
          (f.requester_id = (select auth.uid()) and f.addressee_id = profile_showcase.user_id)
          or (f.addressee_id = (select auth.uid()) and f.requester_id = profile_showcase.user_id)
        )
    )
  );

-- Écriture : seulement sa propre ligne, avec uniquement des badges débloqués.
drop policy if exists showcase_insert on public.profile_showcase;
create policy showcase_insert on public.profile_showcase
  for insert to authenticated
  with check (
    (select auth.uid()) = user_id
    and featured_badges <@ coalesce(
      (select array_agg(ua.achievement_id) from public.user_achievements ua
       where ua.user_id = (select auth.uid())),
      '{}'
    )
  );

drop policy if exists showcase_update on public.profile_showcase;
create policy showcase_update on public.profile_showcase
  for update to authenticated
  using ((select auth.uid()) = user_id)
  with check (
    (select auth.uid()) = user_id
    and featured_badges <@ coalesce(
      (select array_agg(ua.achievement_id) from public.user_achievements ua
       where ua.user_id = (select auth.uid())),
      '{}'
    )
  );

drop policy if exists showcase_delete on public.profile_showcase;
create policy showcase_delete on public.profile_showcase
  for delete to authenticated
  using ((select auth.uid()) = user_id);
