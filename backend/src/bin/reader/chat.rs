//! Only message-derived tasks require these joins. No message bodies,
//! conversation lists or peer identities are granted to the service.
use super::Projection;
use crate::reader_scope::Source;

mod academy {
    //! Course chat participation rules and eligible peer identities.
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn exists(select: SelectStatement) -> Expr {
        Expr::exists(select)
    }

    pub(super) fn reader_chat_runs(_source: super::Source) -> SelectStatement {
        Query::select()
            .columns([("r", "id"), ("r", "organisation_id")])
            .from_as(("public", "course_runs"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id"))
                    .equals(("r", "organisation_id"))
                    .and(Expr::col(("o", "archived_at")).is_null()),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "company_premium_settings"),
                "p",
                Expr::col(("p", "organisation_id"))
                    .equals(("o", "id"))
                    .and(Expr::col(("p", "enabled")))
                    .and(Expr::col(("p", "activation"))),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "installation_identity"),
                "i",
                Expr::val(true),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "platform_lms_settings"),
                "s",
                Expr::col(("s", "singleton")).equals(("i", "singleton")),
            )
            .and_where(Expr::col(("r", "archived_at")).is_null())
            .and_where(
                Expr::col(("i", "edition"))
                    .ne("internal")
                    .or(Expr::col(("s", "enabled"))),
            )
            .take()
    }

    pub(super) fn reader_chat_teachers(source: super::Source) -> SelectStatement {
        let lecturer_role = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"]))
                .take(),
        );
        let blocked = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "company_lecturer_blocks"), "b")
                .and_where(Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")))
                .and_where(Expr::col(("b", "lecturer_id")).equals(("p", "id")))
                .and_where(Expr::col(("b", "blocked")))
                .take(),
        );
        Query::select()
            .column(("r", "id"))
            .expr_as(Expr::col(("c", "lecturer_id")), "user_id")
            .from_as(source.table("reader_chat_runs"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "course_run_id")).equals(("r", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id"))
                    .equals(("j", "id"))
                    .and(Expr::col(("c", "status")).eq("confirmed")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("c", "lecturer_id"))
                    .and(Expr::col(("p", "active"))),
            )
            .and_where(lecturer_role)
            .and_where(blocked.not())
            .take()
    }

    pub(super) fn reader_chat_peers(source: super::Source) -> SelectStatement {
        let teacher = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(source.table("reader_chat_teachers"), "t")
                .and_where(Expr::col(("t", "id")).equals(("r", "id")))
                .and_where(Expr::col(("t", "user_id")).equals(("p", "id")))
                .take(),
        );
        let participant_role = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("u", "role")).eq("participant"))
                .take(),
        );
        let participant_membership = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "company_participant_memberships"), "c")
                .and_where(Expr::col(("c", "organisation_id")).equals(("r", "organisation_id")))
                .and_where(Expr::col(("c", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("c", "status")).eq("active"))
                .take(),
        );
        let enrolment = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "course_enrolments"), "e")
                .and_where(Expr::col(("e", "course_run_id")).equals(("r", "id")))
                .and_where(Expr::col(("e", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
                .take(),
        );
        Query::select()
            .expr_as(Expr::col(("room", "id")), "room_id")
            .column(("m", "user_id"))
            .from_as(("public", "chat_rooms"), "room")
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_members"),
                "m",
                Expr::col(("m", "room_id"))
                    .equals(("room", "id"))
                    .and(Expr::col(("m", "removed_at")).is_null()),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("m", "user_id"))
                    .and(Expr::col(("p", "active"))),
            )
            .join_as(
                JoinType::InnerJoin,
                source.table("reader_chat_runs"),
                "r",
                Expr::col(("r", "id")).equals(("room", "course_run_id")),
            )
            .and_where(Expr::col(("room", "kind")).eq("participant_course"))
            .and_where(teacher.or(participant_role.and(participant_membership).and(enrolment)))
            .take()
    }
}
mod contacts {
    use super::super::messaging::contact_permission;
    use crate::{commands::uid, reader_scope::Source};
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn reader_chat_contacts(source: Source) -> SelectStatement {
        Query::select()
            .column(("m", "room_id"))
            .from_as(("public", "chat_members"), "m")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("m", "user_id"))
                    .and(Expr::col(("p", "active")).eq(true)),
            )
            .and_where(Expr::col(("m", "user_id")).ne(uid()))
            .and_where(Expr::col(("m", "removed_at")).is_null())
            .and_where(contact_permission(source, Expr::col(("m", "user_id"))))
            .with_cte(source.contact_history())
            .take()
    }

    #[test]
    fn chat_contacts_share_one_actor_history_in_durable_and_preview_reads() {
        for (source, schema) in [(Source::Private, r#""private"."#), (Source::Local, "")] {
            let sql = reader_chat_contacts(source)
                .to_string(sea_query::PostgresQueryBuilder)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            assert_eq!(sql.matches("reader_chat_history").count(), 1);
            assert!(sql.contains(r#""history" AS MATERIALIZED"#), "{sql}");
            assert!(
                sql.contains(&format!(
                    r#"SELECT "lecturer_id", "client_id" FROM {schema}"reader_chat_history""#
                )),
                "{sql}"
            );
            for (peer, actor) in [("lecturer_id", "client_id"), ("client_id", "lecturer_id")] {
                let membership = format!(
                    r#""m"."user_id" IN (SELECT "{peer}" FROM "history" WHERE "{actor}" = (SELECT auth.uid()))"#
                );
                assert!(sql.contains(&membership), "{sql}");
            }
            assert!(sql.contains(r#""m"."removed_at" IS NULL"#));
            assert!(sql.contains(r#""p"."active""#));
            assert!(sql.contains("reader_chat_peers"));
        }
    }
}
mod history {
    //! Direct client and lecturer history relationships from claims and organisations.
    use crate::commands::uid;
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    pub(super) fn reader_chat_history(_: super::Source) -> SelectStatement {
        let organization = Func::cust("coalesce")
            .arg(Expr::col(("r", "organisation_id")))
            .arg(Expr::col(("q", "organisation_id")))
            .arg(Expr::col(("o", "organisation_id")))
            .arg(Expr::col(("l", "organisation_id")));
        let role = |user: Expr, roles: &'static [&'static str]| {
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("public", "user_roles"))
                    .and_where(Expr::col("user_id").eq(user))
                    .and_where(Expr::col("role").is_in(roles.to_vec()))
                    .take(),
            )
        };
        Query::select()
            .expr_as(Expr::col(("c", "lecturer_id")), "lecturer_id")
            .expr_as(Expr::col(("m", "user_id")), "client_id")
            .from_as(("public", "job_claims"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("j", "course_run_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "client_course_requests"),
                "q",
                Expr::col(("q", "job_id")).equals(("j", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "job_commission_offers"),
                "o",
                Expr::col(("o", "job_id")).equals(("j", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "claim_revenue_ledger"),
                "l",
                Expr::col(("l", "claim_id")).equals(("c", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "org",
                Expr::col(("org", "id"))
                    .eq(organization)
                    .and(Expr::col(("org", "archived_at")).is_null()),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "client_organisation_memberships"),
                "m",
                Expr::col(("m", "organisation_id"))
                    .equals(("org", "id"))
                    .and(Expr::col(("m", "removed_at")).is_null()),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "client",
                Expr::col(("client", "id"))
                    .equals(("m", "user_id"))
                    .and(Expr::col(("client", "active"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "teacher",
                Expr::col(("teacher", "id"))
                    .equals(("c", "lecturer_id"))
                    .and(Expr::col(("teacher", "active"))),
            )
            .and_where(Expr::col(("c", "status")).is_in(["confirmed", "cancelled"]))
            .and_where(
                uid()
                    .eq(Expr::col(("m", "user_id")))
                    .or(uid().eq(Expr::col(("c", "lecturer_id")))),
            )
            .and_where(
                Expr::col(("r", "organisation_id")).is_null().or(Expr::col((
                    "r",
                    "organisation_id",
                ))
                .equals(("org", "id"))),
            )
            .and_where(
                Expr::col(("q", "organisation_id")).is_null().or(Expr::col((
                    "q",
                    "organisation_id",
                ))
                .equals(("org", "id"))),
            )
            .and_where(
                Expr::col(("o", "organisation_id")).is_null().or(Expr::col((
                    "o",
                    "organisation_id",
                ))
                .equals(("org", "id"))),
            )
            .and_where(
                Expr::col(("l", "organisation_id")).is_null().or(Expr::col((
                    "l",
                    "organisation_id",
                ))
                .equals(("org", "id"))),
            )
            .and_where(role(Expr::col(("m", "user_id")), &["client"]))
            .and_where(role(
                Expr::col(("c", "lecturer_id")),
                &["lecturer", "senior_lecturer"],
            ))
            .take()
    }
}
mod rooms {
    use crate::commands::uid;
    use crate::reader_scope::Source;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn reader_task_rooms(source: Source) -> SelectStatement {
        let management = source.grant("courses.manage");
        let client = Query::select()
            .expr(Expr::val(1))
            .from_as(source.table("reader_lms_clients"), "x")
            .and_where(Expr::col(("x", "organisation_id")).equals(("c", "organisation_id")))
            .take();
        let teacher = Query::select()
            .expr(Expr::val(1))
            .from_as(source.table("reader_chat_teachers"), "t")
            .and_where(Expr::col(("t", "id")).equals(("c", "id")))
            .and_where(Expr::col(("t", "user_id")).equals(("m", "user_id")))
            .take();
        let participant = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(source.table("reader_chat_runs"), "c")
                .and_where(Expr::col(("c", "id")).equals(("r", "course_run_id")))
                .and_where(
                    management
                        .or(Expr::exists(client))
                        .or(Expr::exists(teacher)),
                )
                .take(),
        );
        let unblocked = Query::select()
            .column("id")
            .from(source.table("reader_unblocked_jobs"))
            .take();
        let job_access = Expr::col(("r", "job_id"))
            .is_null()
            .or(source.grant("jobs.manage"))
            .or(Expr::col(("r", "job_id")).in_subquery(unblocked));
        let kind_access = Expr::case(
            Expr::col(("r", "kind")).eq("participant_course"),
            participant,
        )
        .finally(job_access);
        let general_role = Query::select()
            .expr(Expr::val(1))
            .from(source.table("reader_roles"))
            .and_where(Expr::col("role").is_in(["owner", "admin", "lecturer", "senior_lecturer"]))
            .take();
        let managed_role = Query::select()
            .expr(Expr::val(1))
            .from(source.table("reader_roles"))
            .and_where(Expr::col("role").is_in([
                "admin",
                "owner",
                "management",
                "senior_lecturer",
                "lecturer",
            ]))
            .take();
        let dm_contact = Query::select()
            .column("room_id")
            .from(source.table("reader_chat_contacts"))
            .take();
        Query::select()
            .expr(Expr::col(("r", "id")))
            .from_as(("public", "chat_rooms"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_members"),
                "m",
                Expr::col(("m", "room_id")).equals(("r", "id")),
            )
            .and_where(Expr::col(("m", "user_id")).eq(scalar(Query::select().expr(uid()).take())))
            .and_where(Expr::col(("m", "removed_at")).is_null())
            .and_where(scalar(
                Query::select()
                    .column("operational")
                    .from(source.table("reader_identity"))
                    .take(),
            ))
            .and_where(kind_access.into())
            .and_where(
                Expr::col(("r", "kind"))
                    .ne("general")
                    .or(Expr::exists(general_role)),
            )
            .and_where(
                Expr::col(("r", "kind"))
                    .is_not_in(["topic", "lecturer_course"])
                    .or(Expr::exists(managed_role)),
            )
            .and_where(
                Expr::col(("r", "kind"))
                    .ne("dm")
                    .or(Expr::col(("r", "id")).in_subquery(dm_contact)),
            )
            .take()
    }

    fn scalar(query: SelectStatement) -> Expr {
        Expr::SubQuery(None, Box::new(query.into()))
    }

    #[test]
    fn room_membership_uses_uncorrelated_actor_sets_in_both_scopes() {
        for (source, schema) in [(Source::Private, r#""private"."#), (Source::Local, "")] {
            let sql = reader_task_rooms(source).to_string(sea_query::PostgresQueryBuilder);
            for (outer, key, view) in [
                ("id", "room_id", "reader_chat_contacts"),
                ("job_id", "id", "reader_unblocked_jobs"),
            ] {
                let membership =
                    format!(r#""r"."{outer}" IN (SELECT "{key}" FROM {schema}"{view}")"#);
                assert!(sql.contains(&membership), "{sql}");
            }
            for condition in [
                r#""m"."removed_at" IS NULL"#,
                r#""r"."job_id" IS NULL"#,
                "jobs.manage",
                "courses.manage",
                "participant_course",
                "lecturer_course",
                "general",
                "dm",
            ] {
                assert!(sql.contains(condition), "{sql}");
            }
        }
    }
}
mod search {
    use crate::commands::path;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn chat_search_rows() -> SelectStatement {
        let task_room = Query::select()
            .column("id")
            .from(("private", "reader_task_rooms"))
            .and_where(Expr::col("id").equals(("m", "room_id")))
            .take();
        let peer = Query::select()
            .column("room_id")
            .from_as(("private", "reader_chat_peers"), "p")
            .and_where(Expr::col(("p", "room_id")).equals(("m", "room_id")))
            .and_where(Expr::col(("p", "user_id")).equals(("a", "id")))
            .take();
        let installation = Query::select()
            .column("edition")
            .from(("private", "reader_installation"))
            .and_where(Expr::col("edition").eq("internal"))
            .take();
        let hidden = Query::select()
            .column("message_id")
            .from_as(("private", "chat_hidden_messages"), "h")
            .and_where(Expr::col(("h", "message_id")).equals(("m", "id")))
            .and_where(Expr::col(("h", "user_id")).equals(("a", "id")))
            .take();
        Query::select()
            .columns([
                ("m", "id"),
                ("m", "room_id"),
                ("m", "body"),
                ("m", "created_at"),
                ("room", "course_run_id"),
                ("a", "operational"),
            ])
            .from_as(("private", "reader_identity"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_members"),
                "cm",
                Expr::col(("cm", "user_id"))
                    .equals(("a", "id"))
                    .and(Expr::col(("cm", "removed_at")).is_null()),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_rooms"),
                "room",
                Expr::col(("room", "id")).equals(("cm", "room_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "messages"),
                "m",
                Expr::col(("m", "room_id")).equals(("room", "id")),
            )
            .and_where(path().eq("/rpc/unified_search"))
            .and_where(Expr::exists(installation))
            .and_where(
                Expr::col(("a", "operational"))
                    .and(Expr::exists(task_room))
                    .or(Expr::col(("a", "participant"))
                        .and(Expr::col(("room", "kind")).eq("participant_course"))
                        .and(Expr::exists(peer))),
            )
            .and_where(Expr::col(("m", "deleted_at")).is_null())
            .and_where(Expr::exists(hidden).not())
            .take()
    }
}
room_registry!(PROJECTIONS, {
    "reader_chat_runs" => academy::reader_chat_runs,
    "reader_chat_teachers" => academy::reader_chat_teachers,
    "reader_chat_peers" => academy::reader_chat_peers,
    "reader_chat_history" => history::reader_chat_history,
    "reader_chat_contacts" => contacts::reader_chat_contacts,
    "reader_task_rooms" => rooms::reader_task_rooms,
});

// Secrets are available only on a separate read-only connection. No login
// serving an authenticated transaction is granted access to this view.
pub(super) fn keys(out: &mut impl std::io::Write, login: &str) -> std::io::Result<()> {
    let (guard, projection) = key_queries(login);
    writeln!(
        out,
        r#"begin;
 set local search_path=pg_catalog;
 set local lock_timeout='5s';
 {guard};
 drop view if exists private.chat_backend_keys;
 create view private.chat_backend_keys with (security_barrier=true) as
 {projection};
 revoke all on private.chat_backend_keys from public,anon,authenticated,service_role;
 grant usage on schema private to "{login}";
 grant select on private.chat_backend_keys to "{login}";
 -- PostgreSQL checks function execution against the invoker of the view.
 -- Keep vault schema usage and all direct secret reads unavailable.
 grant execute on function vault._crypto_aead_det_decrypt(bytea,bytea,bigint,bytea,bytea) to "{login}";
 commit;"#
    )
}

fn key_queries(login: &str) -> (String, String) {
    use sea_query::{
        Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query,
        extension::postgres::PgBinOper,
    };

    let membership = Query::select()
        .expr(Expr::val(1))
        .from_as(("pg_catalog", "pg_auth_members"), "m")
        .and_where(
            Expr::col(("r", "oid")).is_in([Expr::col(("m", "member")), Expr::col(("m", "roleid"))]),
        )
        .take();
    let elevated = Expr::col(("r", "rolsuper"))
        .or(Expr::col(("r", "rolcreatedb")))
        .or(Expr::col(("r", "rolcreaterole")))
        .or(Expr::col(("r", "rolreplication")))
        .or(Expr::col(("r", "rolbypassrls")))
        .or(Expr::col(("r", "rolinherit")));
    let vault_access = Expr::from(
        Func::cust("pg_catalog.has_table_privilege")
            .arg(Expr::col(("r", "oid")))
            .arg("vault.decrypted_secrets")
            .arg("SELECT"),
    );
    let safe = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("pg_catalog", "pg_roles"), "r")
            .and_where(Expr::col(("r", "rolname")).eq(login))
            .and_where(Expr::col(("r", "rolcanlogin")))
            .and_where(elevated.not())
            .and_where(Expr::exists(membership).not())
            .and_where(vault_access.not())
            .and_where(
                Expr::from(
                    Func::cust("pg_catalog.has_schema_privilege")
                        .arg(Expr::col(("r", "oid")))
                        .arg("vault")
                        .arg("USAGE"),
                )
                .not(),
            )
            .take(),
    );
    let role: Expr = Expr::case(safe, login.to_owned()).finally("").into();
    let guard = Query::select()
        .expr(role.cast_as("regrole"))
        .to_string(PostgresQueryBuilder);

    let secret = |key| {
        Expr::col(("v", "decrypted_secret"))
            .cast_as("jsonb")
            .binary(PgBinOper::CastJsonField, key)
    };
    let projection = Query::select()
        .columns([("k", "version"), ("k", "active")])
        .expr_as(secret("encryption_key"), "encryption")
        .expr_as(secret("authentication_key"), "authentication")
        .expr_as(secret("request_hmac_key"), "retry")
        .from_as(("private", "chat_encryption_keys"), "k")
        .join_as(
            JoinType::InnerJoin,
            ("vault", "decrypted_secrets"),
            "v",
            Expr::col(("v", "id")).equals(("k", "secret_id")),
        )
        .and_where(Expr::custom_keyword("CURRENT_USER").eq(Expr::custom_keyword("SESSION_USER")))
        .and_where(Expr::custom_keyword("SESSION_USER").eq(login))
        .to_string(PostgresQueryBuilder);
    (guard, projection)
}
pub(super) const SEARCH: &[Projection] =
    &[built_view!("chat_search_rows", search::chat_search_rows())];

#[test]
fn reviewer_room_queries_use_local_reader_views_and_keep_physical_tables() {
    use sea_query::PostgresQueryBuilder;

    let local = room_views(Source::Local);
    let private = room_views(Source::Private);
    for ((name, local), (private_name, private)) in local.zip(private) {
        assert_eq!(name, private_name);
        let local = local.to_string(PostgresQueryBuilder);
        let private = private.to_string(PostgresQueryBuilder);
        assert!(!local.contains(r#""private"."reader_"#), "{name}: {local}");
        if name == "reader_task_rooms" {
            assert!(local.contains(r#""reader_identity""#));
            assert!(private.contains(r#""private"."reader_identity""#));
            assert!(local.contains(r#""public"."chat_rooms""#));
        }
        if name == "reader_chat_history" {
            assert_eq!(local, private);
        }
    }
}

#[test]
fn chat_key_view_grants_only_its_required_vault_function() {
    let mut out = Vec::new();
    keys(&mut out, "isolated_chat").unwrap();
    let sql = String::from_utf8(out).unwrap();
    assert!(sql.contains("has_schema_privilege"));
    assert!(sql.contains(r#"grant execute on function vault._crypto_aead_det_decrypt(bytea,bytea,bigint,bytea,bytea) to "isolated_chat";"#));
    assert!(!sql.contains("grant usage on schema vault"));
    assert!(!sql.contains("grant select on vault."));
}
