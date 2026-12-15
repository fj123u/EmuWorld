-- ============================================================
-- Ensure the owner can INSERT and UPDATE their own `profiles` row.
-- Run this in the Supabase SQL editor if the Public Profile toggle
-- silently fails — it means the project is missing write policies on
-- `profiles`. Safe to re-run.
-- ============================================================

-- Owner can insert their own profile row (needed for upsert on first toggle).
drop policy if exists profiles_owner_insert on public.profiles;
create policy profiles_owner_insert
  on public.profiles
  for insert
  with check (auth.uid() = id);

-- Owner can update their own profile row.
drop policy if exists profiles_owner_update on public.profiles;
create policy profiles_owner_update
  on public.profiles
  for update
  using (auth.uid() = id)
  with check (auth.uid() = id);

-- Owner can always read their own row (existing public-read policy only
-- covers rows where public_profile = true, so we still need this when the
-- profile is private).
drop policy if exists profiles_owner_read on public.profiles;
create policy profiles_owner_read
  on public.profiles
  for select
  using (auth.uid() = id);
