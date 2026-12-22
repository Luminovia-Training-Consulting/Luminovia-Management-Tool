//! Offline provisioning for a dedicated NOINHERIT LTI worker login.
//! Never provision the reader login or PostgREST authenticator here.
use sea_query::{PostgresQueryBuilder, SelectStatement};
use std::io::{self, Write};

mod registration {
    use crate::commands::member;
    use sea_query::JoinType::InnerJoin;
    use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query, SelectStatement};
    use std::io::{self, Write};

    fn c(alias: &'static str, field: &'static str) -> Expr {
        Expr::col((alias, field))
    }
    fn courses(field: &'static str, internal: bool) -> SelectStatement {
        let mut query = Query::select();
        query
            .column(field)
            .from(("private", "lw_course"))
            .and_where(Expr::col("op").eq("register"));
        if internal {
            query.and_where(Expr::col("edition").eq("internal"));
        }
        query
    }
    fn lock(
        table: (&'static str, &'static str),
        field: &'static str,
        condition: Expr,
    ) -> SelectStatement {
        Query::select()
            .column(field)
            .from(table)
            .and_where(condition)
            .take()
    }
    fn grant() -> SelectStatement {
        let course = Query::select()
            .expr(1)
            .from_as(("private", "lw_course"), "c")
            .and_where(c("c", "op").eq("register"))
            .and_where(c("c", "proof").equals(("g", "token_hash")))
            .and_where(c("c", "id").equals(("g", "run_id")))
            .take();
        Query::select()
            .columns([
                "run_id",
                "actor",
                "session_id",
                "provider_origin",
                "jwks_uri",
                "verification_key",
                "allow_roster",
                "allow_grades",
            ])
            .from_as(("private", "lti_registration_grants"), "g")
            .and_where(c("g", "expires_at").gt(Func::cust("clock_timestamp")))
            .and_where(Expr::exists(course))
            .take()
    }
    fn session() -> SelectStatement {
        let targets = Query::select()
            .columns(["session_id", "actor"])
            .from(("private", "lw_grant"))
            .take();
        lock(
            ("auth", "sessions"),
            "id",
            Expr::tuple([Expr::col("id"), Expr::col("user_id")])
                .in_subquery(targets)
                .and(
                    Expr::col("not_after")
                        .is_null()
                        .or(Expr::col("not_after").gt(Func::cust("clock_timestamp"))),
                ),
        )
    }
    fn manager() -> SelectStatement {
        let permit = Query::select()
            .expr(1)
            .from_as(("private", "lw_roles"), "u")
            .join_as(
                InnerJoin,
                ("public", "role_permissions"),
                "r",
                c("r", "role").equals(("u", "role")),
            )
            .and_where(c("r", "permission").eq("courses.manage"))
            .take();
        Query::select()
            .columns([("g", "actor"), ("g", "run_id"), ("g", "verification_key")])
            .from_as(("private", "lw_grant"), "g")
            .join_as(
                InnerJoin,
                ("private", "lw_session"),
                "s",
                c("s", "id").equals(("g", "session_id")),
            )
            .join_as(
                InnerJoin,
                ("private", "lw_profile"),
                "p",
                c("p", "id").equals(("g", "actor")),
            )
            .and_where(Expr::exists(permit))
            .take()
    }
    fn pending() -> SelectStatement {
        let matching = Query::select()
            .expr(1)
            .from_as(("private", "lw_manager"), "m")
            .and_where(c("m", "run_id").equals(("t", "run_id")))
            .and_where(c("m", "verification_key").equals(("t", "tool_public_key")))
            .take();
        Query::select()
            .columns([
                "id",
                "run_id",
                "title",
                "client_id",
                "login_uri",
                "redirect_uri",
                "target_uri",
                "active",
                "tool_public_key",
                "nrps_enabled",
                "ags_enabled",
                "deep_link_uri",
                "registration_scopes",
            ])
            .from_as(("private", "lti_course_registrations"), "t")
            .and_where(c("t", "active").not())
            .and_where(Expr::exists(matching))
            .take()
    }
    pub(super) fn install(out: &mut impl Write) -> io::Result<()> {
        for (name, query, rights) in [
            (
                "run",
                lock(
                    ("public", "course_runs"),
                    "id",
                    Expr::col("archived_at")
                        .is_null()
                        .and(Expr::col("id").in_subquery(courses("id", false))),
                ),
                "select,update(id)",
            ),
            (
                "platform",
                lock(
                    ("private", "platform_lms_settings"),
                    "singleton",
                    Expr::col("singleton")
                        .and(Expr::col("enabled"))
                        .and(Expr::exists(courses("id", true))),
                ),
                "select,update(singleton)",
            ),
            (
                "org",
                lock(
                    ("public", "organisations"),
                    "id",
                    Expr::col("archived_at")
                        .is_null()
                        .and(Expr::col("id").in_subquery(courses("organisation_id", false))),
                ),
                "select,update(id)",
            ),
            (
                "premium",
                lock(
                    ("private", "company_premium_settings"),
                    "organisation_id",
                    Expr::col("enabled").and(Expr::col("activation")).and(
                        Expr::col("organisation_id").in_subquery(courses("organisation_id", true)),
                    ),
                ),
                "select,update(organisation_id)",
            ),
            ("grant", grant(), "select,delete,update(run_id)"),
        ] {
            super::view(out, name, &query, rights)?;
        }
        let discovery = Query::select()
            .expr_as(
                Expr::from(Func::cust("to_regclass").arg("auth.sessions")).is_not_null(),
                "native_sessions",
            )
            .to_string(PostgresQueryBuilder);
        writeln!(out, "{discovery} \\gset\n\\if :native_sessions")?;
        super::view(out, "session", &session(), "select,update(id)")?;
        writeln!(out, r"\else")?;
        let fallback = Query::select()
            .expr_as(Expr::val(Option::<String>::None).cast_as("uuid"), "id")
            .and_where(Expr::val(false))
            .take();
        super::view(out, "session", &fallback, "select")?;
        writeln!(out, r"\endif")?;
        let actor_run = Query::select()
            .columns(["actor", "run_id"])
            .from(("private", "lw_manager"))
            .take();
        let audit = Query::select()
            .columns(["actor_id", "action", "resource_id", "details"])
            .from(("public", "audit_events"))
            .and_where(Expr::col("action").eq("course.lti_dynamic_registration_staged"))
            .and_where(
                Expr::tuple([Expr::col("actor_id"), Expr::col("resource_id")])
                    .in_subquery(actor_run),
            )
            .take();
        for (name, query, rights) in [
            (
                "profile",
                lock(
                    ("public", "profiles"),
                    "id",
                    Expr::col("active").and(member("id", "lw_grant", "actor")),
                ),
                "select,update(id)",
            ),
            (
                "roles",
                lock(
                    ("public", "user_roles"),
                    "role",
                    member("user_id", "lw_grant", "actor"),
                ),
                "select,update(role)",
            ),
            ("manager", manager(), "select"),
            (
                "existing",
                lock(
                    ("private", "lti_course_registrations"),
                    "id",
                    member("run_id", "lw_manager", "run_id"),
                ),
                "select",
            ),
            ("pending", pending(), "select,insert"),
            ("audit", audit, "insert"),
        ] {
            super::view(out, name, &query, rights)?;
        }
        Ok(())
    }
}
mod roster {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn statements() -> Vec<(&'static str, SelectStatement, &'static str)> {
        let learners = Query::select()
            .column(("e", "user_id"))
            .from_as(("private", "lw_authorized"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_enrolments"),
                "e",
                Expr::col(("e", "course_run_id"))
                    .equals(("a", "id"))
                    .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("e", "user_id"))
                    .and(Expr::col(("p", "active"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id"))
                    .equals(("p", "id"))
                    .and(Expr::col(("u", "role")).eq("participant")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "company_participant_memberships"),
                "m",
                Expr::col(("m", "user_id"))
                    .equals(("p", "id"))
                    .and(Expr::col(("m", "organisation_id")).equals(("a", "organisation_id")))
                    .and(Expr::col(("m", "status")).eq("active")),
            )
            .and_where(Expr::col(("a", "op")).is_in(["results", "roster"]))
            .take();

        let teachers = Query::select()
            .expr_as(Expr::col(("j", "lecturer_id")), "user_id")
            .from_as(("private", "lw_authorized"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "b",
                Expr::col(("b", "course_run_id")).equals(("a", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "j",
                Expr::col(("j", "job_id"))
                    .equals(("b", "id"))
                    .and(Expr::col(("j", "status")).eq("confirmed")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("j", "lecturer_id"))
                    .and(Expr::col(("p", "active"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id"))
                    .equals(("p", "id"))
                    .and(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"])),
            )
            .and_where(Expr::col(("a", "op")).eq("roster"))
            .and_where(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "company_lecturer_blocks"), "x")
                        .and_where(
                            Expr::col(("x", "organisation_id")).equals(("a", "organisation_id")),
                        )
                        .and_where(Expr::col(("x", "lecturer_id")).equals(("p", "id")))
                        .and_where(Expr::col(("x", "blocked")))
                        .take(),
                )
                .not(),
            )
            .and_where(
                Expr::col(("a", "edition")).eq("internal").or(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "academy_course_instructors"), "t")
                        .and_where(Expr::col(("t", "course_id")).equals(("a", "id")))
                        .and_where(Expr::col(("t", "instructor_id")).equals(("p", "id")))
                        .and_where(Expr::col(("t", "claim_id")).equals(("j", "id")))
                        .and_where(Expr::col(("t", "released_at")).is_null())
                        .take(),
                )),
            )
            .take();

        let subject = Query::select()
            .columns([("a", "id"), ("a", "organisation_id"), ("s", "user_id")])
            .from_as(("private", "lw_authorized"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "lw_subjects"),
                "s",
                Expr::col(("a", "deployment"))
                    .equals(("s", "registration_id"))
                    .and(Expr::col(("a", "subject")).equals(("s", "subject_id"))),
            )
            .and_where(Expr::col(("a", "op")).eq("score"))
            .take();

        let learners_in_subject = Query::select()
            .column("user_id")
            .from(("private", "lw_subject"))
            .take();
        let learner_profile = Query::select()
            .column("id")
            .from(("public", "profiles"))
            .and_where(Expr::col("active"))
            .and_where(Expr::col("id").in_subquery(learners_in_subject.clone()))
            .take();
        let learner_role = Query::select()
            .column("user_id")
            .from(("public", "user_roles"))
            .and_where(Expr::col("role").eq("participant"))
            .and_where(Expr::col("user_id").in_subquery(learners_in_subject.clone()))
            .take();
        let membership = Query::select()
            .column("user_id")
            .from(("private", "company_participant_memberships"))
            .and_where(Expr::col("status").eq("active"))
            .and_where(
                Expr::tuple([Expr::col("user_id"), Expr::col("organisation_id")]).in_subquery(
                    Query::select()
                        .columns(["user_id", "organisation_id"])
                        .from(("private", "lw_subject"))
                        .take(),
                ),
            )
            .take();
        let enrolment = Query::select()
            .column("user_id")
            .from(("public", "course_enrolments"))
            .and_where(Expr::col("status").is_in(["enrolled", "completed"]))
            .and_where(
                Expr::tuple([Expr::col("user_id"), Expr::col("course_run_id")]).in_subquery(
                    Query::select()
                        .columns(["user_id", "id"])
                        .from(("private", "lw_subject"))
                        .take(),
                ),
            )
            .take();

        vec![
            ("learners", learners, "select"),
            ("teachers", teachers, "select"),
            ("subject", subject, "select"),
            ("learner_profile", learner_profile, "select,update(id)"),
            ("learner_role", learner_role, "select,update(user_id)"),
            ("membership", membership, "select,update(user_id)"),
            ("enrolment", enrolment, "select,update(user_id)"),
        ]
    }
}
mod scope {
    use crate::commands::{setting, setting_uuid};
    use crate::worker_login::worker_session;
    use sea_query::JoinType::{CrossJoin, InnerJoin};
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Asterisk, Expr, ExprTrait, Func, Query, SelectStatement};

    fn c(alias: &'static str, field: &'static str) -> Expr {
        Expr::col((alias, field))
    }
    fn source(table: &'static str, alias: &'static str) -> SelectStatement {
        Query::select()
            .expr(1)
            .from_as(("private", table), alias)
            .take()
    }
    pub(super) fn identity(login: &str) -> SelectStatement {
        Query::select()
            .columns(["installation_id", "edition"])
            .from(("private", "installation_identity"))
            .and_where(Expr::col("singleton"))
            .and_where(worker_session(login))
            .and_where(Expr::col("installation_id").eq(setting_uuid("luminovia.lti_installation")))
            .take()
    }
    pub(super) fn request() -> SelectStatement {
        let proof = Func::cust("decode")
            .arg(
                Func::cust("nullif")
                    .arg(setting("luminovia.lti_proof"))
                    .arg(""),
            )
            .arg("hex");
        Query::select()
            .columns([("i", "edition"), ("i", "installation_id")])
            .expr_as(setting("luminovia.lti_operation"), "op")
            .expr_as(setting_uuid("luminovia.lti_deployment"), "deployment")
            .expr_as(proof, "proof")
            .expr_as(setting_uuid("luminovia.lti_item"), "item")
            .expr_as(setting_uuid("luminovia.lti_subject"), "subject")
            .from_as(("private", "lw_identity"), "i")
            .take()
    }
    pub(super) fn course() -> SelectStatement {
        let edition = c("q", "edition");
        let operation = c("q", "op");
        let platform = source("platform_lms_settings", "s")
            .and_where(c("s", "singleton"))
            .and_where(c("s", "enabled"))
            .take();
        let premium = source("company_premium_settings", "p")
            .and_where(c("p", "organisation_id").equals(("o", "id")))
            .and_where(c("p", "enabled"))
            .and_where(c("p", "activation"))
            .take();
        let internal = edition
            .clone()
            .eq("internal")
            .and(Expr::exists(platform))
            .and(Expr::exists(premium));
        let now = || Func::cust("statement_timestamp");
        let terms = c("l", "terms");
        let modules = terms
            .clone()
            .binary(PgBinOper::GetJsonField, "modules")
            .eq(Expr::val(r#"["lms"]"#).cast_as("jsonb"));
        let licence = source("installation_verified_licence", "l")
            .join_as(
                InnerJoin,
                ("private", "academy_course_access"),
                "a",
                c("a", "installation_id").equals(("l", "installation_id")),
            )
            .and_where(c("l", "installation_id").equals(("q", "installation_id")))
            .and_where(c("l", "starts_at").lte(now()))
            .and_where(c("l", "expires_at").gt(now()))
            .and_where(
                terms
                    .binary(PgBinOper::CastJsonField, "release_commit")
                    .eq(c("a", "release_commit")),
            )
            .and_where(Expr::from(Func::coalesce([modules, Expr::val(false)])))
            .take();
        let grant = source("lti_registration_grants", "g")
            .and_where(c("g", "run_id").equals(("c", "id")))
            .and_where(c("g", "token_hash").equals(("q", "proof")))
            .and_where(c("g", "expires_at").gt(Func::cust("clock_timestamp")))
            .take();
        let deployment = c("q", "deployment");
        let matched = deployment.clone().equals(("r", "id"));
        let lookup = operation
            .clone()
            .eq("lookup")
            .and(c("r", "client_id").eq(setting("luminovia.lti_client")))
            .and(deployment.is_null().or(matched.clone()));
        let registered = source("lti_course_registrations", "r")
            .and_where(c("r", "run_id").equals(("c", "id")))
            .and_where(c("r", "active"))
            .and_where(c("r", "tool_public_key").is_not_null())
            .and_where(lookup.or(operation.clone().ne("lookup").and(matched)))
            .take();
        Query::select()
            .columns([("c", "id"), ("c", "organisation_id")])
            .column(("q", Asterisk))
            .from_as(("private", "lw_request"), "q")
            .join_as(CrossJoin, ("public", "course_runs"), "c", Expr::val(true))
            .join_as(
                InnerJoin,
                ("public", "organisations"),
                "o",
                c("o", "id")
                    .equals(("c", "organisation_id"))
                    .and(c("o", "archived_at").is_null()),
            )
            .and_where(c("c", "archived_at").is_null())
            .and_where(internal.or(edition.ne("internal").and(Expr::exists(licence))))
            .and_where(
                operation
                    .clone()
                    .eq("register")
                    .and(Expr::exists(grant))
                    .or(operation.ne("register").and(Expr::exists(registered))),
            )
            .take()
    }
}
mod tool {
    //! LTI tool registration and operation authorization projections.
    use crate::commands::setting;
    use sea_query::extension::postgres::PgFunc;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn c(alias: &'static str, field: &'static str) -> Expr {
        Expr::col((alias, field))
    }

    fn source(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
        Query::select()
            .expr(1)
            .from_as((schema, table), alias)
            .take()
    }

    pub(super) fn tool() -> SelectStatement {
        let tokens = source("private", "lti_service_tokens", "k")
        .and_where(c("k", "registration_id").equals(("t", "id")))
        .and_where(c("k", "registration_version").equals(("t", "version")))
        .and_where(c("k", "token_hash").equals(("c", "proof")))
        .and_where(c("k", "expires_at").gt(sea_query::Func::cust("statement_timestamp")))
        .and_where(
            c("c", "op")
                .eq("roster")
                .and(c("t", "nrps_enabled"))
                .and(
                    Expr::val(
                        "https://purl.imsglobal.org/spec/lti-nrps/scope/contextmembership.readonly",
                    )
                    .eq(PgFunc::any(c("k", "scopes"))),
                )
                .or(c("t", "ags_enabled").and(
                    c("c", "op")
                        .is_in(["read", "list"])
                        .and(
                            Expr::val(
                                "https://purl.imsglobal.org/spec/lti-ags/scope/lineitem.readonly",
                            )
                            .eq(PgFunc::any(c("k", "scopes"))),
                        )
                        .or(c("c", "op")
                            .is_in(["create", "update", "delete", "read", "list"])
                            .and(
                                Expr::val("https://purl.imsglobal.org/spec/lti-ags/scope/lineitem")
                                    .eq(PgFunc::any(c("k", "scopes"))),
                            ))
                        .or(c("c", "op").eq("score").and(
                            Expr::val("https://purl.imsglobal.org/spec/lti-ags/scope/score")
                                .eq(PgFunc::any(c("k", "scopes"))),
                        ))
                        .or(c("c", "op").eq("results").and(
                            Expr::val(
                                "https://purl.imsglobal.org/spec/lti-ags/scope/result.readonly",
                            )
                            .eq(PgFunc::any(c("k", "scopes"))),
                        )),
                )),
        )
        .take();
        let operation = c("c", "op");
        let deployment = c("c", "deployment");
        let matching = c("t", "id").equals(("c", "deployment"));
        let lookup = operation
            .clone()
            .eq("lookup")
            .and(c("t", "client_id").eq(setting("luminovia.lti_client")))
            .and(deployment.is_null().or(matching.clone()));
        let service = matching.and(
            operation
                .clone()
                .eq("issue")
                .or(operation
                    .eq("receive")
                    .and(c("t", "deep_link_uri").is_not_null()))
                .or(Expr::exists(tokens)),
        );
        let allowed = source("private", "lw_course", "c")
            .and_where(c("c", "id").equals(("t", "run_id")))
            .and_where(lookup.or(service))
            .take();
        Query::select()
            .columns([
                ("t", "id"),
                ("t", "run_id"),
                ("t", "version"),
                ("t", "context_id"),
                ("t", "target_uri"),
                ("t", "deep_link_uri"),
                ("t", "ags_enabled"),
                ("t", "nrps_enabled"),
                ("t", "tool_public_key"),
                ("t", "registration_scopes"),
            ])
            .from_as(("private", "lti_course_registrations"), "t")
            .and_where(c("t", "active"))
            .and_where(c("t", "tool_public_key").is_not_null())
            .and_where(Expr::exists(allowed))
            .take()
    }

    pub(super) fn authorized() -> SelectStatement {
        Query::select()
            .column(("c", sea_query::Asterisk))
            .column(("t", "version"))
            .from_as(("private", "lw_tool"), "t")
            .join_as(
                JoinType::InnerJoin,
                ("private", "lw_course"),
                "c",
                c("c", "id")
                    .equals(("t", "run_id"))
                    .and(c("c", "deployment").equals(("t", "id"))),
            )
            .and_where(c("c", "op").ne("lookup"))
            .take()
    }
}
mod write {
    use sea_query::{Asterisk, Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn authorized_issue() -> Expr {
        Expr::col("registration_id").in_subquery(
            Query::select()
                .column("deployment")
                .from(("private", "lw_authorized"))
                .and_where(Expr::col("op").eq("issue"))
                .take(),
        )
    }

    pub(super) fn before_roster() -> Vec<(&'static str, SelectStatement, &'static str)> {
        let assertions = Query::select()
            .column(Asterisk)
            .from(("private", "lti_tool_assertions"))
            .and_where(authorized_issue())
            .take();
        let tokens = Query::select()
            .columns([
                "token_hash",
                "registration_id",
                "registration_version",
                "scopes",
                "expires_at",
            ])
            .from(("private", "lti_service_tokens"))
            .and_where(authorized_issue())
            .take();
        let stage_auth = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "lw_authorized"), "a")
            .and_where(Expr::col(("a", "op")).eq("receive"))
            .and_where(Expr::col(("a", "deployment")).equals(("s", "registration_id")))
            .and_where(Expr::col(("a", "version")).equals(("s", "registration_version")))
            .and_where(Expr::col(("a", "proof")).equals(("s", "data_hash")))
            .and_where(Expr::col(("s", "expires_at")).gt(sea_query::Func::cust("clock_timestamp")))
            .take();
        let stage = Query::select()
            .columns(["id", "responded", "selection", "portal_origin"])
            .from_as(("private", "lti_deep_link_selections"), "s")
            .and_where(Expr::exists(stage_auth))
            .take();
        let links = Query::select()
            .columns(["id", "target_uri", "custom"])
            .from(("private", "lti_resource_links"))
            .and_where(Expr::col("active"))
            .and_where(
                Expr::col("registration_id").in_subquery(
                    Query::select()
                        .column("deployment")
                        .from(("private", "lw_authorized"))
                        .and_where(Expr::col("op").is_in(["roster", "create", "update"]))
                        .take(),
                ),
            )
            .take();
        let item_auth = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "lw_authorized"), "a")
            .and_where(Expr::col(("a", "deployment")).equals(("m", "registration_id")))
            .and_where(
                Expr::col(("a", "op"))
                    .is_in(["list", "create"])
                    .or(Expr::col(("a", "op"))
                        .is_in(["update", "delete", "read", "score", "results"])
                        .and(Expr::col(("m", "id")).equals(("a", "item")))),
            )
            .take();
        let items = Query::select()
            .columns([
                "id",
                "registration_id",
                "resource_link_id",
                "label",
                "score_maximum",
                "resource_id",
                "tag",
                "starts_at",
                "ends_at",
                "archived_at",
            ])
            .from_as(("private", "lti_ags_lineitems"), "m")
            .and_where(Expr::exists(item_auth))
            .take();
        let result_auth = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "lw_authorized"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "lti_ags_lineitems"),
                "m",
                Expr::col(("m", "registration_id"))
                    .equals(("a", "deployment"))
                    .and(Expr::col(("m", "id")).equals(("a", "item")))
                    .and(Expr::col(("m", "archived_at")).is_null()),
            )
            .and_where(Expr::col(("g", "registration_id")).equals(("a", "deployment")))
            .and_where(Expr::col(("g", "line_item_id")).equals(("a", "item")))
            .and_where(
                Expr::col(("a", "op"))
                    .eq("results")
                    .or(Expr::col(("a", "op"))
                        .eq("score")
                        .and(Expr::col(("a", "subject")).equals(("g", "subject_id")))),
            )
            .take();
        let results = Query::select()
            .columns([
                "registration_id",
                "line_item_id",
                "subject_id",
                "source_at",
                "score_ratio",
                "activity_progress",
                "grading_progress",
                "comment",
            ])
            .from_as(("private", "lti_ags_results"), "g")
            .and_where(Expr::exists(result_auth))
            .take();
        let subject_auth = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "lw_authorized"), "a")
            .and_where(Expr::col(("s", "registration_id")).equals(("a", "deployment")))
            .and_where(
                Expr::col(("a", "op"))
                    .is_in(["roster", "results"])
                    .or(Expr::col(("a", "op"))
                        .eq("score")
                        .and(Expr::col(("a", "subject")).equals(("s", "subject_id")))),
            )
            .take();
        let subjects = Query::select()
            .columns(["registration_id", "user_id", "subject_id"])
            .from_as(("private", "lti_subjects"), "s")
            .and_where(Expr::exists(subject_auth))
            .take();
        vec![
            ("assertions", assertions, "select,insert,delete"),
            ("tokens", tokens, "select,insert,delete"),
            ("stage", stage, "select,update(responded,selection)"),
            ("links", links, "select,update(id)"),
            ("items", items, "select,update(registration_id)"),
            ("results", results, "select"),
            ("subjects", subjects, "select,update(registration_id)"),
        ]
    }

    pub(super) fn after_roster() -> Vec<(&'static str, SelectStatement, &'static str)> {
        let operation = || crate::commands::setting("luminovia.lti_operation");
        let new_subjects = Query::select()
            .columns(["registration_id", "user_id"])
            .from(("private", "lw_subjects"))
            .and_where(operation().eq("roster"))
            .and_where(
                Expr::col("user_id")
                    .in_subquery(
                        Query::select()
                            .column("user_id")
                            .from(("private", "lw_learners"))
                            .take(),
                    )
                    .or(Expr::col("user_id").in_subquery(
                        Query::select()
                            .column("user_id")
                            .from(("private", "lw_teachers"))
                            .take(),
                    )),
            )
            .take();
        let new_items = Query::select()
            .column(Asterisk)
            .from(("private", "lw_items"))
            .and_where(operation().eq("create"))
            .and_where(Expr::col("archived_at").is_null())
            .take();
        let edit_items = Query::select()
            .column(Asterisk)
            .from(("private", "lw_items"))
            .and_where(operation().eq("update"))
            .and_where(Expr::col("archived_at").is_null())
            .take();
        let retire_items = Query::select()
            .column("archived_at")
            .from(("private", "lw_items"))
            .and_where(operation().eq("delete"))
            .take();
        let scores = Query::select()
            .column(Asterisk)
            .from(("private", "lw_results"))
            .and_where(operation().eq("score"))
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "lw_learner_profile"))
                    .take(),
            ))
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "lw_learner_role"))
                    .take(),
            ))
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "lw_membership"))
                    .take(),
            ))
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "lw_enrolment"))
                    .take(),
            ))
            .take();
        vec![
            ("new_subjects", new_subjects, "select,insert"),
            (
                "new_items",
                new_items,
                "select,insert(label,score_maximum,resource_id,tag,starts_at,ends_at,registration_id,resource_link_id)",
            ),
            (
                "edit_items",
                edit_items,
                "select,update(label,score_maximum,resource_id,tag,starts_at,ends_at)",
            ),
            ("retire_items", retire_items, "select,update(archived_at)"),
            (
                "scores",
                scores,
                "select,insert,update(source_at,score_ratio,activity_progress,grading_progress,comment)",
            ),
        ]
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
        "create or replace view private.lw_{name} with (security_barrier=true) as {rows}{check};
 revoke all on private.lw_{name} from public,anon,authenticated,service_role;
 grant {rights} on private.lw_{name} to service_role;"
    )
}
pub(crate) fn service_views(out: &mut impl Write, login: &str) -> io::Result<()> {
    crate::worker_login::validate_login(login)
        .map_err(|error| io::Error::new(error.kind(), "invalid LTI worker login"))?;
    let initial = [
        (
            "identity",
            scope::identity(login),
            "select,update(installation_id)",
        ),
        ("request", scope::request(), "select"),
        ("course", scope::course(), "select"),
        ("tool", tool::tool(), "select,update(id)"),
        ("authorized", tool::authorized(), "select"),
    ];
    for (name, query, rights) in initial
        .into_iter()
        .chain(write::before_roster())
        .chain(roster::statements())
        .chain(write::after_roster())
    {
        view(out, name, &query, rights)?;
    }
    registration::install(out)
}

#[test]
fn launch_worker_keeps_proof_scope_and_both_session_branches() {
    let course = scope::course().to_string(PostgresQueryBuilder);
    assert!(course.contains(r#""g"."token_hash" = "q"."proof""#));
    assert!(course.contains(r#""q"."deployment" IS NULL"#));
    let tool = tool::tool().to_string(PostgresQueryBuilder);
    assert!(tool.contains(r#""k"."registration_version" = "t"."version""#));
    assert!(tool.contains(r#""k"."token_hash" = "c"."proof""#));
    assert!(tool.contains("scope/contextmembership.readonly"));
    let mut buffer = Vec::new();
    service_views(&mut buffer, "launch_fixture").unwrap();
    let sql = String::from_utf8(buffer).unwrap();
    assert_eq!(
        sql.matches("create or replace view private.lw_session ")
            .count(),
        2
    );
    assert!(sql.contains(r"\if :native_sessions"));
    assert!(sql.contains(r#"CAST(NULL AS uuid) AS "id" WHERE FALSE"#));
    assert_eq!(
        service_views(&mut Vec::new(), "service_role")
            .unwrap_err()
            .to_string(),
        "invalid LTI worker login"
    );
}
