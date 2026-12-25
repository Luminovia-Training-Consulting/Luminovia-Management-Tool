//! Offline provisioning for a dedicated NOINHERIT company integration worker login.
//! Never provision the reader login or PostgREST authenticator here.
use sea_query::{PostgresQueryBuilder, SelectStatement};
use std::io::{self, Write};

mod audit {
    use crate::commands::member;
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, Query, SelectStatement};

    pub(super) fn restriction() -> Expr {
        let details = |field| Expr::col("details").binary(PgBinOper::CastJsonField, field);
        let target = Query::select()
            .columns(["issued_by", "course"])
            .expr(Expr::col("user_id").cast_as("text"))
            .expr(Expr::col("key_id").cast_as("text"))
            .from(("private", "ciw_target"))
            .take();
        Expr::col("action")
            .eq("course.enrolment.changed")
            .and(details("status").eq("enrolled"))
            .and(
                Expr::tuple([
                    Expr::col("actor_id"),
                    Expr::col("resource_id"),
                    details("user_id"),
                    details("integration_key_id"),
                ])
                .in_subquery(target),
            )
    }

    pub(super) fn audit() -> SelectStatement {
        Query::select()
            .columns(["actor_id", "action", "resource_id", "details"])
            .from(("public", "audit_events"))
            .and_where(restriction())
            .take()
    }
    pub(super) fn rooms() -> SelectStatement {
        Query::select()
            .column("id")
            .from(("public", "chat_rooms"))
            .and_where(Expr::col("kind").eq("participant_course"))
            .and_where(member("course_run_id", "ciw_enrol", "course_run_id"))
            .take()
    }
    fn room_rows(table: (&'static str, &'static str), extra: &[&'static str]) -> SelectStatement {
        Query::select()
            .columns(["room_id", "user_id"])
            .columns(extra.iter().copied())
            .from(table)
            .and_where(member("room_id", "ciw_rooms", "id"))
            .and_where(member("user_id", "ciw_enrol", "user_id"))
            .take()
    }
    pub(super) fn origins() -> SelectStatement {
        room_rows(
            ("private", "participant_chat_origins"),
            &["assignment", "manual", "unknown"],
        )
    }
    pub(super) fn members() -> SelectStatement {
        room_rows(("public", "chat_members"), &["joined_at", "removed_at"])
    }
}
mod enrol {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn profile() -> SelectStatement {
        Query::select()
            .column("id")
            .from(("public", "profiles"))
            .and_where(Expr::col("active"))
            .and_where(
                Expr::col("luminovia_user_id").eq(crate::commands::setting("luminovia.ciw_person")),
            )
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "ciw_access"))
                    .and_where(Expr::col("purpose").eq("course-enrolment"))
                    .take(),
            ))
            .take()
    }

    pub(super) fn role() -> SelectStatement {
        Query::select()
            .column("user_id")
            .from(("public", "user_roles"))
            .and_where(Expr::col("role").eq("participant"))
            .and_where(
                Expr::col("user_id").in_subquery(
                    Query::select()
                        .column("id")
                        .from(("private", "ciw_profile"))
                        .take(),
                ),
            )
            .take()
    }

    pub(super) fn membership() -> SelectStatement {
        Query::select()
            .column("user_id")
            .from(("private", "company_participant_memberships"))
            .and_where(Expr::col("status").eq("active"))
            .and_where(
                Expr::col("user_id").in_subquery(
                    Query::select()
                        .column("user_id")
                        .from(("private", "ciw_role"))
                        .take(),
                ),
            )
            .and_where(
                Expr::col("organisation_id").in_subquery(
                    Query::select()
                        .column("organisation_id")
                        .from(("private", "ciw_access"))
                        .and_where(Expr::col("purpose").eq("course-enrolment"))
                        .take(),
                ),
            )
            .take()
    }

    pub(super) fn target() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("a", "course")), "course")
            .columns([("m", "user_id"), ("a", "issued_by")])
            .expr_as(Expr::col(("a", "id")), "key_id")
            .from_as(("private", "ciw_access"), "a")
            .join_as(
                JoinType::CrossJoin,
                ("private", "ciw_membership"),
                "m",
                Expr::val(true),
            )
            .and_where(Expr::col(("a", "purpose")).eq("course-enrolment"))
            .take()
    }

    pub(super) fn prior() -> SelectStatement {
        Query::select()
            .columns(["course_run_id", "status"])
            .from(("public", "course_enrolments"))
            .and_where(
                Expr::tuple([Expr::col("course_run_id"), Expr::col("user_id")]).in_subquery(
                    Query::select()
                        .columns(["course", "user_id"])
                        .from(("private", "ciw_target"))
                        .take(),
                ),
            )
            .take()
    }

    pub(super) fn enrol() -> SelectStatement {
        Query::select()
            .columns(["course_run_id", "user_id", "status", "enrolled_by"])
            .from(("public", "course_enrolments"))
            .and_where(Expr::col("status").eq("enrolled"))
            .and_where(
                Expr::tuple([
                    Expr::col("course_run_id"),
                    Expr::col("user_id"),
                    Expr::col("enrolled_by"),
                ])
                .in_subquery(
                    Query::select()
                        .columns(["course", "user_id", "issued_by"])
                        .from(("private", "ciw_target"))
                        .take(),
                ),
            )
            .take()
    }
}
mod identity {
    use crate::commands::{setting, setting_uuid};
    use crate::worker_login::worker_session;
    use sea_query::JoinType::{CrossJoin, InnerJoin};
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

    fn c(alias: &'static str, field: &'static str) -> Expr {
        Expr::col((alias, field))
    }
    fn source(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
        Query::select()
            .expr(1)
            .from_as((schema, table), alias)
            .take()
    }
    pub(super) fn identity(login: &str) -> SelectStatement {
        let now = || Func::cust("statement_timestamp");
        let licence = source("private", "installation_verified_licence", "l")
            .join_as(
                InnerJoin,
                ("private", "academy_course_access"),
                "a",
                c("a", "installation_id").equals(("l", "installation_id")),
            )
            .and_where(c("l", "installation_id").equals(("i", "installation_id")))
            .and_where(c("l", "starts_at").lte(now()))
            .and_where(c("l", "expires_at").gt(now()))
            .and_where(
                c("l", "terms")
                    .binary(PgBinOper::CastJsonField, "release_commit")
                    .eq(c("a", "release_commit")),
            )
            .take();
        Query::select()
            .columns([("i", "installation_id"), ("i", "edition")])
            .from_as(("private", "installation_identity"), "i")
            .and_where(c("i", "singleton"))
            .and_where(worker_session(login))
            .and_where(c("i", "installation_id").eq(setting_uuid("luminovia.ciw_installation")))
            .and_where(c("i", "edition").eq("internal").or(Expr::exists(licence)))
            .take()
    }
    pub(super) fn proof() -> Expr {
        // The local setting contains a second digest, never the reusable RPC hash.
        let encoded = Func::cust("encode").arg(c("k", "secret_hash")).arg("hex");
        let digest: Expr = Func::cust("sha256")
            .arg(Func::cust("convert_to").arg(encoded).arg("UTF8"))
            .into();
        let provided = Func::cust("nullif")
            .arg(setting("luminovia.ciw_proof"))
            .arg("");
        digest.eq(Func::cust("decode").arg(provided).arg("hex"))
    }
    fn permitted(permission: &'static str) -> Expr {
        Expr::exists(
            source("public", "role_permissions", "r")
                .and_where(c("r", "role").equals(("u", "role")))
                .and_where(c("r", "permission").eq(permission))
                .take(),
        )
    }
    pub(super) fn credential() -> SelectStatement {
        let membership = source("public", "client_organisation_memberships", "m")
            .and_where(c("m", "user_id").equals(("p", "id")))
            .and_where(c("m", "organisation_id").equals(("k", "organisation_id")))
            .and_where(c("m", "removed_at").is_null())
            .take();
        let verified = source("auth", "users", "a")
            .and_where(c("a", "id").equals(("p", "id")))
            .and_where(c("a", "email_confirmed_at").is_not_null())
            .take();
        let role = c("u", "role");
        let internal = c("i", "edition").eq("internal").and(
            role.clone()
                .is_in(["owner", "admin"])
                .or(role
                    .clone()
                    .eq("management")
                    .and(permitted("organisations.manage")))
                .or(role.clone().eq("client").and(Expr::exists(membership))),
        );
        let external = c("i", "edition")
            .ne("internal")
            .and(role.eq("admin"))
            .and(Expr::exists(verified))
            .and(permitted("courses.manage"));
        let authorized = source("public", "user_roles", "u")
            .and_where(c("u", "user_id").equals(("p", "id")))
            .and_where(internal.or(external))
            .take();
        Query::select()
            .columns([
                ("k", "id"),
                ("k", "organisation_id"),
                ("k", "issued_by"),
                ("k", "purpose"),
                ("i", "edition"),
            ])
            .from_as(("private", "company_integration_keys"), "k")
            .join_as(CrossJoin, ("private", "ciw_identity"), "i", Expr::val(true))
            .join_as(
                InnerJoin,
                ("public", "profiles"),
                "p",
                c("p", "id")
                    .equals(("k", "issued_by"))
                    .and(c("p", "active")),
            )
            .and_where(c("k", "id").eq(setting_uuid("luminovia.ciw_key")))
            .and_where(c("k", "purpose").eq(setting("luminovia.ciw_purpose")))
            .and_where(c("k", "purpose").is_in([
                "course-index",
                "course-report",
                "course-enrolment",
            ]))
            .and_where(proof())
            .and_where(c("k", "revoked_at").is_null())
            .and_where(c("k", "expires_at").gt(Func::cust("clock_timestamp")))
            .and_where(Expr::exists(authorized))
            .take()
    }
}
mod report {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn platform() -> SelectStatement {
        let scope = Query::select()
            .expr(Expr::val(1))
            .from(("private", "ciw_scope"))
            .and_where(Expr::col("edition").eq("internal"))
            .take();
        Query::select()
            .column(("platform_lms_settings", "singleton"))
            .from(("private", "platform_lms_settings"))
            .and_where(Expr::col(("platform_lms_settings", "singleton")))
            .and_where(Expr::col(("platform_lms_settings", "enabled")))
            .and_where(Expr::exists(scope))
            .take()
    }

    pub(super) fn premium() -> SelectStatement {
        let scope = Query::select()
            .expr(Expr::val(1))
            .from(("private", "ciw_scope"))
            .and_where(Expr::col("edition").eq("internal"))
            .take();
        Query::select()
            .column(("company_premium_settings", "organisation_id"))
            .from(("private", "company_premium_settings"))
            .and_where(Expr::col(("company_premium_settings", "enabled")))
            .and_where(Expr::col(("company_premium_settings", "activation")))
            .and_where(
                Expr::col(("company_premium_settings", "organisation_id")).in_subquery(
                    Query::select()
                        .column("organisation_id")
                        .from(("private", "ciw_scope"))
                        .and_where(Expr::col("edition").eq("internal"))
                        .take(),
                ),
            )
            .and_where(Expr::exists(scope))
            .take()
    }

    pub(super) fn access() -> SelectStatement {
        let platform = Query::select()
            .expr(Expr::val(1))
            .from(("private", "ciw_platform"))
            .take();
        let premium = Query::select()
            .expr(Expr::val(1))
            .from(("private", "ciw_premium"))
            .take();
        Query::select()
            .column(("s", sea_query::Asterisk))
            .from_as(("private", "ciw_scope"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "ciw_run"),
                "r",
                Expr::col(("r", "id"))
                    .equals(("s", "course"))
                    .and(Expr::col(("r", "organisation_id")).equals(("s", "organisation_id"))),
            )
            .and_where(
                Expr::col(("s", "edition"))
                    .ne("internal")
                    .or(Expr::exists(platform).and(Expr::exists(premium))),
            )
            .take()
    }

    pub(super) fn sessions() -> SelectStatement {
        Query::select()
            .column(("course_sessions", "course_run_id"))
            .from(("public", "course_sessions"))
            .and_where(
                Expr::col(("course_sessions", "course_run_id")).in_subquery(
                    Query::select()
                        .column("course")
                        .from(("private", "ciw_access"))
                        .and_where(Expr::col("purpose").eq("course-report"))
                        .take(),
                ),
            )
            .take()
    }

    pub(super) fn report() -> SelectStatement {
        let participant = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("u", "role")).eq("participant"))
            .take();
        let membership = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "company_participant_memberships"), "m")
            .and_where(Expr::col(("m", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("m", "organisation_id")).equals(("a", "organisation_id")))
            .and_where(Expr::col(("m", "status")).eq("active"))
            .take();
        Query::select()
            .column(("e", "status"))
            .from_as(("private", "ciw_access"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_enrolments"),
                "e",
                Expr::col(("e", "course_run_id")).equals(("a", "course")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("e", "user_id"))
                    .and(Expr::col(("p", "active"))),
            )
            .and_where(Expr::col(("a", "purpose")).eq("course-report"))
            .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
            .and_where(Expr::exists(participant))
            .and_where(Expr::exists(membership))
            .take()
    }
}
mod scope {
    //! Company integration credential validation and run scoping.
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn company() -> SelectStatement {
        Query::select()
            .column("id")
            .from(("public", "organisations"))
            .and_where(Expr::col("archived_at").is_null())
            .and_where(
                Expr::col("id").in_subquery(
                    Query::select()
                        .column("organisation_id")
                        .from(("private", "ciw_credential"))
                        .take(),
                ),
            )
            .take()
    }
    pub(super) fn key() -> SelectStatement {
        Query::select()
            .columns([
                ("k", "id"),
                ("k", "window_started_at"),
                ("k", "window_requests"),
                ("k", "last_used_at"),
            ])
            .from_as(("private", "company_integration_keys"), "k")
            .and_where(Expr::col(("k", "revoked_at")).is_null())
            .and_where(Expr::col(("k", "expires_at")).gt(sea_query::Func::cust("clock_timestamp")))
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "ciw_credential"), "c")
                    .join_as(
                        JoinType::InnerJoin,
                        ("private", "ciw_company"),
                        "o",
                        Expr::col(("o", "id")).equals(("c", "organisation_id")),
                    )
                    .and_where(Expr::col(("c", "id")).equals(("k", "id")))
                    .and_where(Expr::col(("c", "organisation_id")).equals(("k", "organisation_id")))
                    .and_where(Expr::col(("c", "issued_by")).equals(("k", "issued_by")))
                    .and_where(Expr::col(("c", "purpose")).equals(("k", "purpose")))
                    .take(),
            ))
            .and_where(super::identity::proof())
            .take()
    }
    pub(super) fn scope() -> SelectStatement {
        let used = sea_query::Func::cust("nullif")
            .arg(crate::commands::setting("luminovia.ciw_used"))
            .arg("")
            .cast_as("timestamptz");
        Query::select()
            .column(("c", sea_query::Asterisk))
            .expr_as(crate::commands::setting_uuid("luminovia.ciw_run"), "course")
            .from_as(("private", "ciw_credential"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", "ciw_key"),
                "k",
                Expr::col(("k", "id")).equals(("c", "id")),
            )
            .and_where(Expr::col(("k", "last_used_at")).eq(used))
            .and_where(Expr::col(("k", "window_requests")).between(1, 60))
            .take()
    }
    pub(super) fn index() -> SelectStatement {
        Query::select()
            .columns([("r", "id"), ("t", "title"), ("r", "time_zone")])
            .from_as(("private", "ciw_scope"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "organisation_id")).equals(("s", "organisation_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .and_where(Expr::col(("s", "purpose")).eq("course-index"))
            .and_where(Expr::col(("r", "archived_at")).is_null())
            .and_where(Expr::col(("r", "published")))
            .take()
    }
    pub(super) fn run() -> SelectStatement {
        Query::select()
            .columns(["id", "organisation_id"])
            .from(("public", "course_runs"))
            .and_where(Expr::col("archived_at").is_null())
            .and_where(Expr::col("published"))
            .and_where(
                Expr::tuple([Expr::col("id"), Expr::col("organisation_id")]).in_subquery(
                    Query::select()
                        .columns(["course", "organisation_id"])
                        .from(("private", "ciw_scope"))
                        .and_where(
                            Expr::col("purpose").is_in(["course-report", "course-enrolment"]),
                        )
                        .take(),
                ),
            )
            .take()
    }
}
fn view(out: &mut impl Write, name: &str, query: &SelectStatement, rights: &str) -> io::Result<()> {
    let rows = query.to_string(PostgresQueryBuilder);
    let check = if rights.contains("insert") || rights.contains("update") {
        " with cascaded check option"
    } else {
        ""
    };
    writeln!(
        out,
        "create or replace view private.ciw_{name} with (security_barrier=true) as {rows}{check};
 revoke all on private.ciw_{name} from public,anon,authenticated,service_role;
 grant {rights} on private.ciw_{name} to service_role;"
    )
}

pub(crate) fn service_views(out: &mut impl Write, login: &str) -> io::Result<()> {
    crate::worker_login::validate_login(login).map_err(|error| {
        io::Error::new(error.kind(), "invalid company integration worker login")
    })?;
    for (name, query, rights) in [
        (
            "identity",
            identity::identity(login),
            "select,update(installation_id)",
        ),
        ("credential", identity::credential(), "select"),
        ("company", scope::company(), "select,update(id)"),
        (
            "key",
            scope::key(),
            "select,update(window_started_at,window_requests,last_used_at)",
        ),
        ("scope", scope::scope(), "select"),
        ("index", scope::index(), "select"),
        ("run", scope::run(), "select,update(id)"),
        ("platform", report::platform(), "select,update(singleton)"),
        (
            "premium",
            report::premium(),
            "select,update(organisation_id)",
        ),
        ("access", report::access(), "select"),
        ("sessions", report::sessions(), "select"),
        ("report", report::report(), "select"),
        ("profile", enrol::profile(), "select,update(id)"),
        ("role", enrol::role(), "select,update(user_id)"),
        ("membership", enrol::membership(), "select,update(user_id)"),
        ("target", enrol::target(), "select"),
        ("prior", enrol::prior(), "select,update(course_run_id)"),
        ("enrol", enrol::enrol(), "select,insert"),
    ] {
        view(out, name, &query, rights)?;
    }
    view(out, "audit", &audit::audit(), "insert")?;
    crate::audit_producers::INTEGRATION.source(out, login, audit::restriction())?;
    for (name, query, rights) in [
        ("rooms", audit::rooms(), "select,update(id)"),
        (
            "origins",
            audit::origins(),
            "select,insert,update(assignment,manual,unknown)",
        ),
        (
            "members",
            audit::members(),
            "select,insert(room_id,user_id),update(joined_at,removed_at)",
        ),
    ] {
        view(out, name, &query, rights)?;
    }
    super::writers::install_capacity_worker(out, login)
}

#[test]
fn integration_worker_pins_credentials_and_journal_source() {
    let identity = identity::identity("integration_fixture").to_string(PostgresQueryBuilder);
    assert!(identity.contains("SESSION_USER") && identity.contains("'integration_fixture'"));
    let scope = scope::scope().to_string(PostgresQueryBuilder);
    assert!(scope.contains("luminovia.ciw_used"));
    assert!(scope.contains("BETWEEN 1 AND 60"));
    let credential = identity::credential().to_string(PostgresQueryBuilder);
    assert!(credential.contains("luminovia.ciw_proof"));
    assert!(credential.contains("email_confirmed_at"));
    let mut buffer = Vec::new();
    service_views(&mut buffer, "integration_fixture").unwrap();
    let sql = String::from_utf8(buffer).unwrap();
    assert!(sql.contains("private.ciw_journal_source"));
    assert!(sql.contains("'integration_key_id'"));
    assert!(sql.contains("grant select,insert(room_id,user_id),update(joined_at,removed_at) on private.ciw_members to service_role;"));
}
