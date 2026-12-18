//! Raw SQL templates for `local_ops` executed via `docker exec ... psql`.

// Executed via `docker exec ... psql` with BEGIN, SET LOCAL, \gset/\if metacommands, and RPC calls.
pub(super) const COMPENSATION_POLICY_SEED_SQL_TEMPLATE: &str = "begin;\nset local role authenticated;\nset local request.jwt.claims='{claims}';\nselect (public.commission_access()->>'policy_configured')::boolean is false as seed_policy\n\\gset\n\\if :seed_policy\nselect public.configure_compensation_policy(31,73,0);\n\\endif\ncommit;\n";

// Executed via `docker exec ... psql` with BEGIN, SET LOCAL, \gset/\if metacommands, and pinned by unit test.
pub(super) const PREVIEW_ADMIN_SQL_TEMPLATE: &str = "begin;\nset local search_path=pg_catalog;\nselect raw_app_meta_data #>> '{luminovia_preview_bootstrap,state}' = 'pending' as needs_setup\nfrom auth.users\nwhere id = '{id}'::uuid and email = '{email}'\n  and raw_app_meta_data #>> '{luminovia_preview_bootstrap,token}' = '{token}'\n  and raw_app_meta_data #>> '{luminovia_preview_bootstrap,state}' in ('pending','complete')\nfor update\n\\gset\n\\if :needs_setup\ninsert into public.profiles (id, display_name, locale, time_zone, active)\nvalues ('{id}'::uuid, 'Lokale Testverwaltung', 'de', 'Europe/Berlin', true)\non conflict (id) do update set display_name = excluded.display_name,\n  locale = excluded.locale, time_zone = excluded.time_zone, active = excluded.active;\ninsert into public.user_roles (user_id, role) values ('{id}'::uuid, 'admin')\non conflict (user_id, role) do nothing;\nupdate auth.users set encrypted_password = extensions.crypt('admin', extensions.gen_salt('bf')),\n  raw_app_meta_data = jsonb_set(raw_app_meta_data, '{luminovia_preview_bootstrap,state}', '\"complete\"'::jsonb)\nwhere id = '{id}'::uuid returning id as completed_id\n\\gset\n\\endif\ncommit;\n";

pub(super) fn compensation_policy_seed_sql(claims: &serde_json::Value) -> String {
    COMPENSATION_POLICY_SEED_SQL_TEMPLATE.replace("{claims}", &claims.to_string())
}

pub(super) fn preview_admin_sql(id: &str, email: &str, token: &str) -> String {
    PREVIEW_ADMIN_SQL_TEMPLATE
        .replace("{id}", id)
        .replace("{email}", email)
        .replace("{token}", token)
}
