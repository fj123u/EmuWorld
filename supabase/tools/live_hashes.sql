-- Generated from supabase/fingerprint.sql by supabase/test/verify.sh --write: do not edit.
-- Run it on the live project (Supabase SQL editor or execute_sql, default search_path)
-- and put its rows below the header of supabase/test/live-hashes.txt.
-- Structure fingerprint of what EmuWorld added to its Supabase database:
-- one sorted text line per table, column, constraint, index, access rule,
-- function (schemas public and private), trigger, view, grant, storage
-- bucket and realtime table.
-- Same query on the live project (execute_sql) and on the throwaway Postgres
-- of supabase/test/verify.sh: the two outputs must be identical.
-- Long definitions are reduced to their md5, which still compares them whole.
with
tbl as (
  select c.oid, c.relname, c.relrowsecurity, c.relforcerowsecurity, c.relacl, c.relowner
  from pg_class c join pg_namespace n on n.oid = c.relnamespace
  where n.nspname = 'public' and c.relkind in ('r', 'p')
),
fn as (
  select p.oid, p.proname, p.proacl, p.proowner,
         n.nspname || '.' || p.proname || '(' || pg_get_function_identity_arguments(p.oid) || ')' as sig
  from pg_proc p join pg_namespace n on n.oid = p.pronamespace
  where n.nspname in ('public', 'private')
    and not exists (select 1 from pg_depend d where d.classid = 'pg_proc'::regclass and d.objid = p.oid and d.deptype = 'e')
),
roles as (
  select oid, rolname from pg_roles where rolname in ('anon', 'authenticated', 'service_role')
  union all select 0, 'PUBLIC'
),
lines as (
  select 'table|' || relname as line from tbl
  union all
  select 'column|' || t.relname || '|' || a.attname || '|' || format_type(a.atttypid, a.atttypmod)
         || '|' || coalesce(pg_get_expr(d.adbin, d.adrelid), '') || '|' || a.attnotnull || '|' || a.attidentity::text || a.attgenerated::text
  from tbl t join pg_attribute a on a.attrelid = t.oid and a.attnum > 0 and not a.attisdropped
  left join pg_attrdef d on d.adrelid = a.attrelid and d.adnum = a.attnum
  union all
  select 'constraint|' || t.relname || '|' || c.conname || '|' || md5(pg_get_constraintdef(c.oid))
  from tbl t join pg_constraint c on c.conrelid = t.oid
  union all
  select 'index|' || tablename || '|' || indexname || '|' || md5(indexdef)
  from pg_indexes where schemaname = 'public'
  union all
  select 'rls|' || relname || '|' || relrowsecurity || '|' || relforcerowsecurity from tbl
  union all
  select 'policy|' || schemaname || '.' || tablename || '|' || policyname || '|' || cmd || '|' || permissive
         || '|' || array_to_string(array(select r from unnest(roles) r order by r), ',')
         || '|' || md5(coalesce(qual, '') || '#' || coalesce(with_check, ''))
  from pg_policies
  where schemaname = 'public' or (schemaname = 'storage' and tablename = 'objects')
  union all
  select 'function|' || sig || '|' || md5(pg_get_functiondef(oid)) from fn
  union all
  select 'trigger|' || t.relname || '|' || tg.tgname || '|' || md5(pg_get_triggerdef(tg.oid))
  from tbl t join pg_trigger tg on tg.tgrelid = t.oid and not tg.tgisinternal
  union all
  select 'view|' || c.relname || '|' || coalesce(array_to_string(c.reloptions, ','), '') || '|' || md5(pg_get_viewdef(c.oid))
  from pg_class c join pg_namespace n on n.oid = c.relnamespace
  where n.nspname = 'public' and c.relkind = 'v'
  union all
  select 'grant|table|' || t.relname || '|' || r.rolname || '|' || string_agg(x.privilege_type, ',' order by x.privilege_type)
  from tbl t cross join lateral aclexplode(coalesce(t.relacl, acldefault('r', t.relowner))) x
  join roles r on r.oid = x.grantee
  group by t.relname, r.rolname
  union all
  select 'grant|view|' || c.relname || '|' || r.rolname || '|' || string_agg(x.privilege_type, ',' order by x.privilege_type)
  from pg_class c join pg_namespace n on n.oid = c.relnamespace
  cross join lateral aclexplode(coalesce(c.relacl, acldefault('r', c.relowner))) x
  join roles r on r.oid = x.grantee
  where n.nspname = 'public' and c.relkind = 'v'
  group by c.relname, r.rolname
  union all
  select 'grant|column|' || t.relname || '.' || a.attname || '|' || r.rolname || '|' || string_agg(x.privilege_type, ',' order by x.privilege_type)
  from tbl t join pg_attribute a on a.attrelid = t.oid and a.attnum > 0 and not a.attisdropped and a.attacl is not null
  cross join lateral aclexplode(a.attacl) x
  join roles r on r.oid = x.grantee
  group by t.relname, a.attname, r.rolname
  union all
  select 'grant|function|' || f.sig || '|' || r.rolname || '|' || string_agg(x.privilege_type, ',' order by x.privilege_type)
  from fn f cross join lateral aclexplode(coalesce(f.proacl, acldefault('f', f.proowner))) x
  join roles r on r.oid = x.grantee
  group by f.sig, r.rolname
  union all
  select 'grant|schema|' || n.nspname || '|' || r.rolname || '|' || string_agg(x.privilege_type, ',' order by x.privilege_type)
  from pg_namespace n cross join lateral aclexplode(coalesce(n.nspacl, acldefault('n', n.nspowner))) x
  join roles r on r.oid = x.grantee
  where n.nspname in ('public', 'private')
  group by n.nspname, r.rolname
  union all
  select 'bucket|' || id || '|' || public || '|' || coalesce(file_size_limit::text, '') || '|'
         || coalesce(array_to_string(array(select m from unnest(allowed_mime_types) m order by m), ','), '')
  from storage.buckets
  union all
  select 'realtime|' || schemaname || '.' || tablename from pg_publication_tables where pubname = 'supabase_realtime'
  union all
  select 'extension|' || extname from pg_extension where extname in ('pgcrypto', 'uuid-ossp')
)
select k || '|' || n || '|' || h from (select split_part(line, '|', 1) as k, count(*) as n, md5(string_agg(line, chr(10) order by line collate "C")) as h from lines group by 1 union all select 'ALL', count(*), md5(string_agg(line, chr(10) order by line collate "C")) from lines) x order by k collate "C";
