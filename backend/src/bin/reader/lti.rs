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

pub(super) fn session(out: &mut impl Write) -> io::Result<()> {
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
    SESSION.emit(out)?;
    writeln!(out, r"\else")?;
    SESSION.emit_rows(
        out,
        &views::placement_session_disabled().to_string(sea_query::PostgresQueryBuilder),
    )?;
    writeln!(out, r"\endif")
}
#[path = "lti/views.rs"]
mod views;
mod write {
    use crate::commands::{Commands, scalar_field, uid};
    use sea_query::{Expr, ExprTrait, Query};
    use std::io::{self, Write};

    fn member_scalar(relation: &'static str, field: &'static str, filter: Expr) -> Expr {
        Expr::SubQuery(
            None,
            Box::new(
                Query::select()
                    .column(field)
                    .from(("private", relation))
                    .and_where(filter)
                    .take()
                    .into(),
            ),
        )
    }

    fn route_is(route: &'static str) -> Expr {
        exists_relation("lti_placement_scope", Expr::col("route").eq(route))
    }
    fn exists_relation(relation: &'static str, filter: Expr) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", relation))
                .and_where(filter)
                .take(),
        )
    }

    pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let writable = exists_relation(
            "lti_placement_scope",
            Expr::col("writable").and(Expr::col("route").is_in([
                "/rpc/save_course_lti_tool",
                "/rpc/lti_deep_link_review",
                "/rpc/configure_course_lti_advantage",
                "/rpc/configure_course_lti_ags",
                "/rpc/configure_course_lti_deep_link",
            ])),
        );
        c.install_built(
            "placement_",
            writable,
            &[
                (
                    "lock_course",
                    "id",
                    "public.course_runs",
                    Expr::col("id")
                        .eq(scalar_field("lti_placement_scope", "id"))
                        .and(Expr::col("archived_at").is_null()),
                    "select,update(id)",
                ),
                (
                    "lock_actor",
                    "id",
                    "public.profiles",
                    Expr::col("id").eq(uid()).and(Expr::col("active")),
                    "select,update(id)",
                ),
                (
                    "lock_roles",
                    "user_id,role",
                    "public.user_roles",
                    Expr::col("user_id").eq(uid()),
                    "select,update(user_id)",
                ),
                (
                    "audit",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    Expr::col("actor_id")
                        .eq(uid())
                        .and(Expr::col("resource_id").eq(scalar_field("lti_placement_scope", "id")))
                        .and(Expr::col("action").is_in([
                            "course.lti_registration_saved",
                            "course.lti_advantage_configured",
                            "course.lti_ags_configured",
                            "course.lti_deep_link_configured",
                            "course.lti_resource_published",
                            "course.lti_resource_withdrawn",
                        ])),
                    "insert",
                ),
            ],
        )?;

        c.install_built("placement_", route_is("/rpc/save_course_lti_tool"), &[
        ("save", "id,run_id,title,client_id,login_uri,redirect_uri,target_uri,active,version", "private.lti_course_registrations",
            Expr::col("run_id").eq(scalar_field("lti_placement_scope", "id")).and(Expr::col("id").eq(scalar_field("lti_placement_scope", "key"))),
            "select,insert(id,run_id,title,client_id,login_uri,redirect_uri,target_uri,active),update(title,login_uri,redirect_uri,target_uri,active,version)"),
    ])?;

        c.install_built(
            "placement_",
            exists_relation(
                "lti_placement_scope",
                Expr::col("route").is_in([
                    "/rpc/configure_course_lti_advantage",
                    "/rpc/configure_course_lti_ags",
                    "/rpc/configure_course_lti_deep_link",
                ]),
            ),
            &[(
                "configure",
                "id,run_id,tool_public_key,ags_enabled,nrps_enabled,deep_link_uri,version",
                "private.lti_course_registrations",
                Expr::col("id")
                    .eq(scalar_field("lti_placement_scope", "key"))
                    .and(Expr::col("run_id").eq(scalar_field("lti_placement_scope", "id"))),
                "select,update(tool_public_key,ags_enabled,nrps_enabled,deep_link_uri,version)",
            )],
        )?;

        let review = route_is("/rpc/lti_deep_link_review");
        let stage_id = scalar_field("placement_stage", "id");
        let registration_id = scalar_field("placement_stage", "registration_id");
        c.install_built(
            "placement_",
            review,
            &[
                (
                    "pin",
                    "id",
                    "private.lti_course_registrations",
                    Expr::col("id").eq(registration_id.clone()),
                    "select,update(id)",
                ),
                (
                    "withdraw",
                    "id,active",
                    "private.lti_resource_links",
                    Expr::col("id").eq(member_scalar(
                        "lti_placement_scope",
                        "key",
                        Expr::col("intent").eq("withdraw"),
                    )),
                    "select,update(active)",
                ),
                (
                    "resource",
                    "id,registration_id,title,target_uri,custom,active",
                    "private.lti_resource_links",
                    Expr::col("id")
                        .eq(stage_id.clone())
                        .and(Expr::col("registration_id").eq(registration_id.clone())),
                    "select",
                ),
                (
                    "publish",
                    "id,registration_id,title,target_uri,custom",
                    "private.lti_resource_links",
                    Expr::col("id")
                        .eq(stage_id)
                        .and(Expr::col("registration_id").eq(registration_id))
                        .and(scalar_field("lti_placement_scope", "intent").eq("publish")),
                    "insert",
                ),
                (
                    "line",
                    "registration_id,id,resource_link_id,label,score_maximum,resource_id,tag",
                    "private.lti_ags_lineitems",
                    Expr::col("registration_id")
                        .eq(member_scalar(
                            "placement_stage",
                            "registration_id",
                            Expr::col("ags_enabled"),
                        ))
                        .and(Expr::col("id").eq(Expr::col("resource_link_id")))
                        .and(Expr::col("id").eq(member_scalar(
                            "lti_placement_scope",
                            "key",
                            Expr::col("intent").eq("publish"),
                        ))),
                    "insert",
                ),
            ],
        )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn placement_writes_keep_routes_pins_and_grants() {
            let mut output = Vec::new();
            let mut c = Commands::new(&mut output, Some("placement_writer"));
            commands(&mut c).unwrap();
            drop(c);
            let sql = String::from_utf8(output).unwrap();
            assert!(sql.contains("lti_placement_scope"));
            assert!(sql.contains("placement_stage"));
            assert!(sql.contains("/rpc/lti_deep_link_review"));
            assert!(sql.contains("course.lti_resource_withdrawn"));
            assert!(sql.contains(
                "insert(id,run_id,title,client_id,login_uri,redirect_uri,target_uri,active)"
            ));
            assert!(sql.contains(
                "update(tool_public_key,ags_enabled,nrps_enabled,deep_link_uri,version)"
            ));
            assert!(sql.contains("insert"));
        }
    }
}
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
    session(&mut output).unwrap();
    let sql = String::from_utf8(output).unwrap();
    let (active, fallback) = sql.split_once(r"\else").unwrap();
    assert!(active.contains("to_regclass('auth.sessions')"));
    assert!(active.contains("session_id"));
    assert!(fallback.contains(r#"CAST(NULL AS uuid) AS "id""#));
    assert!(fallback.contains("WHERE FALSE"));
}
