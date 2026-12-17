//! Course-scoped placements. No launch credentials or signing keys.
use super::{Projection, commands::Commands};
use sea_query::ExprTrait;
use std::io::{self, Write};

// Separate operator action. The API's normal reader, writer and chat pool
// receive no grants here. Never seed, rotate or print an export identity.
pub(super) fn key(out: &mut impl Write, login: &str) -> io::Result<()> {
    writeln!(
        out,
        r#"begin;
 set local search_path=pg_catalog;
 set local lock_timeout='5s';
 select (case when exists(select from pg_roles r where r.rolname='{login}' and r.rolcanlogin
 and not(r.rolsuper or r.rolcreatedb or r.rolcreaterole or r.rolreplication or r.rolbypassrls or r.rolinherit)
 and not exists(select from pg_auth_members m where r.oid in(m.member,m.roleid))
 and not has_any_column_privilege(r.oid,'private.xapi_export_identity','SELECT')
 and not exists(select from pg_class c join pg_namespace n on c.relnamespace=n.oid
 where ((n.nspname='vault' and c.relname='decrypted_secrets') or (n.nspname='private' and c.relname='chat_backend_keys'))
 and has_any_column_privilege(r.oid,c.oid,'SELECT')))
 and exists(select from private.xapi_export_identity where singleton and pseudonym_key is not null)
 then '{login}' else '' end)::regrole;
 drop view if exists private.xapi_backend_identity;
 create view private.xapi_backend_identity with (security_barrier=true) as
 select pseudonym_key from private.xapi_export_identity
 where singleton and current_user=session_user and session_user='{login}'::name;
 revoke all on private.xapi_backend_identity from public,anon,authenticated,service_role;
 grant usage on schema private to "{login}";
 grant select on private.xapi_backend_identity to "{login}";
 commit;"#
    )
}

pub(super) fn session(out: &mut impl Write, login: &str) -> io::Result<()> {
    let available =
        sea_query::Expr::from(sea_query::Func::cust("pg_catalog.to_regclass").arg("auth.sessions"))
            .is_not_null();
    let probe = sea_query::Query::select()
        .expr_as(available, "native_sessions")
        .to_string(sea_query::PostgresQueryBuilder);
    writeln!(
        out,
        r"{probe} \gset
\if :native_sessions"
    )?;
    SESSION.emit(out, login)?;
    writeln!(out, r"\else")?;
    SESSION.emit_rows(
        out,
        &views::placement_session_disabled().to_string(sea_query::PostgresQueryBuilder),
    )?;
    writeln!(out, r"\endif")
}
#[path = "lti/views.rs"]
mod views;
#[path = "lti/write.rs"]
mod write;

const SESSION: Projection = built_view!("placement_session", views::placement_session());

pub(super) const PROJECTIONS: &[Projection] = &[
    SESSION,
    built_view!("lti_placement_scope", views::lti_placement_scope()),
    built_view!(
        "placement_registration_facts",
        views::placement_registration_facts()
    ),
    built_view!("placement_visible", views::placement_visible()),
    built_view!("placement_links", views::placement_links()),
    built_view!("placement_roster", views::placement_roster()),
    built_view!("placement_columns", views::placement_columns()),
    built_view!("placement_scores", views::placement_scores()),
    built_view!("placement_stage", views::placement_stage()),
    built_view!("placement_delivery", views::placement_delivery()),
    EXPORT,
];

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write::commands(c)
}

// Only the native reader can fetch these rows.
const EXPORT: Projection = built_view!(
    "placement_statement_facts",
    views::placement_statement_facts()
);

#[test]
fn placement_session_installs_empty_uuid_view_when_auth_sessions_are_absent() {
    let mut output = Vec::new();
    session(&mut output, "placement_test").unwrap();
    let sql = String::from_utf8(output).unwrap();
    let (active, fallback) = sql.split_once(r"\else").unwrap();
    assert!(active.contains("to_regclass('auth.sessions')"));
    assert!(active.contains("session_id"));
    assert!(fallback.contains(r#"CAST(NULL AS uuid) AS "id""#));
    assert!(fallback.contains("WHERE FALSE"));
}
