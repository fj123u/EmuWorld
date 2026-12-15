-- Builds supabase/migrations/*_baseline.sql from the live catalogs, read-only.
-- Run it (execute_sql or psql) on the Supabase project; it returns one DDL
-- statement per row, in apply order. Run it after
--   select set_config('search_path', 'pg_catalog', false);
-- so every name that is not in pg_catalog comes out schema-qualified.
-- Function bodies holding \r (written with Windows line endings) come out
-- with raw CRs: the baseline spells those with E'...\r\n...' so they survive
-- any line-ending conversion. Re-check them after a regeneration.
-- Grants are written as the difference with Supabase's defaults: ALL on
-- tables and EXECUTE on functions for anon, authenticated and service_role,
-- plus EXECUTE for PUBLIC on functions.
with
tbl as (
  select c.oid, c.relname, c.relrowsecurity, c.relforcerowsecurity, c.relacl, c.relowner, c.relreplident
  from pg_class c join pg_namespace n on n.oid = c.relnamespace
  where n.nspname = 'public' and c.relkind in ('r', 'p')
),
fn as (
  select p.oid, p.proname, p.proacl, p.proowner, n.nspname,
         format('%I.%I(%s)', n.nspname, p.proname, pg_get_function_identity_arguments(p.oid)) as sig
  from pg_proc p join pg_namespace n on n.oid = p.pronamespace
  where n.nspname in ('public', 'private')
    and not exists (select 1 from pg_depend d where d.classid = 'pg_proc'::regclass and d.objid = p.oid and d.deptype = 'e')
),
api_roles(rolname) as (values ('anon'), ('authenticated'), ('service_role')),
table_privs(priv) as (values ('SELECT'), ('INSERT'), ('UPDATE'), ('DELETE'), ('TRUNCATE'), ('REFERENCES'), ('TRIGGER'), ('MAINTAIN')),
pol as (
  select p.polname, n.nspname, c.relname, p.polpermissive, p.polcmd, p.polroles, p.polqual, p.polwithcheck, p.polrelid
  from pg_policy p join pg_class c on c.oid = p.polrelid join pg_namespace n on n.oid = c.relnamespace
  where n.nspname = 'public' or (n.nspname = 'storage' and c.relname = 'objects')
),
ddl(section, ord, stmt) as (
  select 10, e.extname, format('create extension if not exists %I with schema %I;', e.extname, n.nspname)
  from pg_extension e join pg_namespace n on n.oid = e.extnamespace
  where e.extname in ('pgcrypto', 'uuid-ossp')
  union all
  select 20, t.relname, format(E'create table public.%I (\n%s\n);', t.relname, string_agg(
           format('  %I %s%s%s', a.attname, format_type(a.atttypid, a.atttypmod),
                  case when d.adbin is not null then ' default ' || pg_get_expr(d.adbin, d.adrelid) else '' end,
                  case when a.attnotnull then ' not null' else '' end),
           E',\n' order by a.attnum))
  from tbl t join pg_attribute a on a.attrelid = t.oid and a.attnum > 0 and not a.attisdropped
  left join pg_attrdef d on d.adrelid = a.attrelid and d.adnum = a.attnum
  group by t.relname
  union all
  select 25, t.relname, format('alter table public.%I replica identity %s;', t.relname,
           case t.relreplident when 'f' then 'full' when 'n' then 'nothing' end)
  from tbl t where t.relreplident in ('f', 'n')
  union all
  select case when c.contype = 'f' then 40 else 30 end,
         t.relname || '|' || case c.contype when 'p' then '1' when 'u' then '2' else '3' end || c.conname,
         format('alter table only public.%I add constraint %I %s;', t.relname, c.conname, pg_get_constraintdef(c.oid))
  from tbl t join pg_constraint c on c.conrelid = t.oid
  union all
  select 50, i.relname, pg_get_indexdef(i.oid) || ';'
  from tbl t join pg_index x on x.indrelid = t.oid join pg_class i on i.oid = x.indexrelid
  where not exists (select 1 from pg_constraint c where c.conindid = i.oid and c.conrelid = t.oid and c.contype in ('p', 'u', 'x'))
  union all
  select 55, '', E'create schema if not exists private;\ngrant usage on schema private to authenticated;'
  union all
  select 60, f.nspname || '|' || f.sig, rtrim(pg_get_functiondef(f.oid), E'\n') || ';' from fn f
  union all
  select 70, c.relname, format(E'create or replace view public.%I%s as\n%s', c.relname,
           case when c.reloptions is null then '' else ' with (' || array_to_string(c.reloptions, ', ') || ')' end,
           pg_get_viewdef(c.oid))
  from pg_class c join pg_namespace n on n.oid = c.relnamespace
  where n.nspname = 'public' and c.relkind = 'v'
  union all
  select 80, t.relname || '|' || tg.tgname, pg_get_triggerdef(tg.oid) || ';'
  from tbl t join pg_trigger tg on tg.tgrelid = t.oid and not tg.tgisinternal
  union all
  select 90, t.relname, format('alter table public.%I enable row level security;', t.relname)
         || case when t.relforcerowsecurity then format(E'\nalter table public.%I force row level security;', t.relname) else '' end
  from tbl t where t.relrowsecurity
  union all
  select case when p.nspname = 'public' then 100 else 130 end, p.relname || '|' || p.polname,
         format(E'create policy %I on %I.%I\n  as %s for %s to %s%s%s;', p.polname, p.nspname, p.relname,
           case when p.polpermissive then 'permissive' else 'restrictive' end,
           case p.polcmd when 'r' then 'select' when 'a' then 'insert' when 'w' then 'update' when 'd' then 'delete' else 'all' end,
           case when p.polroles = '{0}' then 'public'
                else (select string_agg(quote_ident(r.rolname), ', ' order by r.rolname) from pg_roles r where r.oid = any (p.polroles)) end,
           case when p.polqual is null then '' else E'\n  using (' || pg_get_expr(p.polqual, p.polrelid) || ')' end,
           case when p.polwithcheck is null then '' else E'\n  with check (' || pg_get_expr(p.polwithcheck, p.polrelid) || ')' end)
  from pol p
  union all
  -- table privileges the API roles lack compared to Supabase's default ALL
  select 110, '1|' || t.relname || '|' || r.rolname,
         format('revoke %s on public.%I from %I;', string_agg(lower(tp.priv), ', ' order by tp.priv), t.relname, r.rolname)
  from tbl t cross join api_roles r cross join table_privs tp
  where not exists (select 1 from aclexplode(coalesce(t.relacl, acldefault('r', t.relowner))) x
                    where x.grantee = (select oid from pg_roles where rolname = r.rolname) and x.privilege_type = tp.priv)
  group by t.relname, r.rolname
  union all
  -- view privileges the API roles lack compared to Supabase's default ALL
  select 110, '0|' || c.relname || '|' || r.rolname,
         format('revoke %s on public.%I from %I;', string_agg(lower(tp.priv), ', ' order by tp.priv), c.relname, r.rolname)
  from pg_class c join pg_namespace n on n.oid = c.relnamespace cross join api_roles r cross join table_privs tp
  where n.nspname = 'public' and c.relkind = 'v'
    and not exists (select 1 from aclexplode(coalesce(c.relacl, acldefault('r', c.relowner))) x
                    where x.grantee = (select oid from pg_roles where rolname = r.rolname) and x.privilege_type = tp.priv)
  group by c.relname, r.rolname
  union all
  -- column privileges granted on top of the table ones
  select 110, '2|' || t.relname || '|' || a.attname || '|' || pr.rolname,
         format('grant %s (%I) on public.%I to %I;', lower(x.privilege_type), a.attname, t.relname, pr.rolname)
  from tbl t join pg_attribute a on a.attrelid = t.oid and a.attnum > 0 and not a.attisdropped and a.attacl is not null
  cross join lateral aclexplode(a.attacl) x
  join pg_roles pr on pr.oid = x.grantee
  where pr.rolname in ('anon', 'authenticated', 'service_role')
  union all
  -- function EXECUTE revoked from PUBLIC or from an API role
  select 110, '3|' || f.sig || '|' || g.grantee,
         format('revoke execute on function %s from %s;', f.sig, g.grantee)
  from fn f cross join (values ('public', 0::oid), ('anon', null), ('authenticated', null), ('service_role', null)) g(grantee, goid)
  where f.nspname = 'public'
    and not exists (select 1 from aclexplode(coalesce(f.proacl, acldefault('f', f.proowner))) x
                    where x.privilege_type = 'EXECUTE'
                      and x.grantee = coalesce(g.goid, (select oid from pg_roles where rolname = g.grantee)))
  union all
  -- private functions: nobody but the roles listed in their ACL
  select 110, '4|' || f.sig, format('revoke all on function %s from public, anon, authenticated, service_role;', f.sig)
         || coalesce((select string_agg(format(E'\ngrant execute on function %s to %I;', f.sig, r.rolname), '' order by r.rolname)
                      from aclexplode(f.proacl) x join pg_roles r on r.oid = x.grantee
                      where r.rolname in ('anon', 'authenticated', 'service_role')), '')
  from fn f where f.nspname = 'private'
  union all
  select 120, b.id, format('insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types) values (%L, %L, %s, %s, %s) on conflict (id) do nothing;',
           b.id, b.name, case when b.public then 'true' else 'false' end, coalesce(b.file_size_limit::text, 'null'),
           case when b.allowed_mime_types is null then 'null' else quote_literal(b.allowed_mime_types::text) || '::text[]' end)
  from storage.buckets b
  union all
  select 140, '', 'alter publication supabase_realtime add table '
         || string_agg(format('%I.%I', schemaname, tablename), ', ' order by tablename) || ';'
  from pg_publication_tables where pubname = 'supabase_realtime'
)
select section, ord, stmt from ddl order by section, ord collate "C";
