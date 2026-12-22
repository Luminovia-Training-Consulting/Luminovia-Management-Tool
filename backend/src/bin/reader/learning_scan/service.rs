//! Offline worker provisioning only. Use a dedicated NOINHERIT login
//! that can SET ROLE service_role, never an HTTP reader or writer login.
use std::io::{self, Write};
mod intake {
    //! Pin the dedicated worker session to an installation and upload before
    //! looking up the actor or deriving a lease scope.
    use crate::commands::{setting, setting_uuid};
    use sea_query::{
        Expr, ExprTrait, Func,
        JoinType::{CrossJoin, InnerJoin, LeftJoin},
        Query, SelectStatement,
    };

    fn upload(login: &str) -> SelectStatement {
        Query::select()
            .from_as(("private", "installation_identity"), "i")
            .join_as(CrossJoin, ("public", "documents"), "d", Expr::val(true))
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "document_id")).equals(("d", "id")),
            )
            .and_where(crate::worker_login::worker_session(login))
            .and_where(Expr::col(("i", "singleton")))
            .take()
    }

    /// The verified files service supplies no user ID.
    pub(super) fn uploader(login: &str) -> SelectStatement {
        upload(login)
            .expr_as(Expr::col(("v", "uploaded_by")), "actor")
            .and_where(
                Expr::col(("i", "installation_id")).eq(setting_uuid("luminovia.scan_installation")),
            )
            .and_where(Expr::col(("v", "document_id")).eq(setting_uuid("luminovia.scan_doc")))
            .and_where(Expr::col(("v", "id")).eq(setting_uuid("luminovia.scan_version")))
            .and_where(Expr::col(("d", "kind")).is_in([
                "material",
                "chat",
                "participant_submission",
                "portfolio_evidence",
                "h5p_package",
                "scorm_package",
                "invoice",
                "expense_receipt",
            ]))
            .take()
    }

    fn allowed_source() -> Expr {
        let source = setting("luminovia.scan_scope");
        let academy = Expr::col(("a", "version_id"));
        let submission = Expr::col(("t", "version_id"));
        let personal = Expr::col(("d", "scope")).eq("personal");
        let kind = Expr::col(("d", "kind"));
        let chat = Expr::col(("d", "scope"))
            .eq("room")
            .and(kind.clone().eq("chat"))
            .and(Expr::col(("d", "message_only")))
            .and(Expr::col(("d", "room_id")).equals(("a", "room_id")));
        let purpose: Expr = Expr::case(Expr::col(("a", "purpose")).eq("course_chat"), chat)
            .finally(personal.clone().and(kind.clone().eq("material")))
            .into();
        let package = Expr::col(("p", "version_id"))
            .is_not_null()
            .or(Expr::col(("h", "version_id")).is_not_null())
            .or(Expr::col(("s", "version_id")).is_not_null());
        Expr::case(
            source.clone().eq("academy"),
            academy
                .clone()
                .is_not_null()
                .and(submission.clone().is_null())
                .and(purpose),
        )
        .case(
            source.clone().eq("submission"),
            kind.eq("participant_submission")
                .and(submission.clone().is_not_null())
                .and(academy.clone().is_null())
                .and(personal.clone()),
        )
        .case(
            source.eq("learning"),
            personal
                .and(academy.is_null())
                .and(submission.is_null())
                .and(package),
        )
        .finally(false)
        .into()
    }

    // Keep lease release possible after membership revocation or expiry.
    pub(super) fn scope(login: &str) -> SelectStatement {
        let mut query = upload(login);
        query
            .expr_as(Expr::col(("d", "id")), "document_id")
            .expr_as(Expr::col(("v", "id")), "version_id")
            .expr_as(Expr::col(("v", "uploaded_by")), "actor")
            .columns([("d", "kind"), ("i", "installation_id"), ("i", "edition")])
            .expr_as(
                Func::coalesce(["a", "h", "s", "t"].map(|alias| Expr::col((alias, "run_id")))),
                "run_id",
            )
            .columns([
                ("a", "room_id"),
                ("a", "session_id"),
                ("a", "purpose"),
                ("a", "release_commit"),
                ("t", "assignment_id"),
                ("t", "is_exam"),
            ])
            .expr_as(
                Func::coalesce(
                    ["a", "p", "h", "s", "t"].map(|alias| Expr::col((alias, "expected_sha256"))),
                ),
                "expected_sha256",
            )
            .expr_as(setting_uuid("luminovia.scan_lease"), "lease")
            .expr_as(setting("luminovia.scan_state"), "outcome")
            .expr_as(
                Func::cust("NULLIF")
                    .arg(setting("luminovia.scan_hash"))
                    .arg(""),
                "digest",
            )
            .expr_as(
                Func::cust("NULLIF")
                    .arg(setting("luminovia.scan_scanner"))
                    .arg(""),
                "scanner",
            );
        for (table, alias, kind) in [
            ("academy_course_material_intake", "a", None),
            (
                "learning_portfolio_uploads",
                "p",
                Some("portfolio_evidence"),
            ),
            ("course_h5p_packages", "h", Some("h5p_package")),
            ("course_scorm_packages", "s", Some("scorm_package")),
            ("course_submissions", "t", None),
        ] {
            let mut matched = Expr::col((alias, "version_id")).equals(("v", "id"));
            if let Some(kind) = kind {
                matched = matched.and(Expr::col(("d", "kind")).eq(kind));
            }
            query.join_as(LeftJoin, ("private", table), alias, matched);
        }
        for (field, key) in [
            (("i", "installation_id"), "luminovia.scan_installation"),
            (("v", "uploaded_by"), "luminovia.scan_actor"),
            (("d", "id"), "luminovia.scan_doc"),
            (("v", "id"), "luminovia.scan_version"),
        ] {
            query.and_where(Expr::col(field).cast_as("text").eq(setting(key)));
        }
        query
            .and_where(Expr::col(("d", "owner_id")).equals(("v", "uploaded_by")))
            .and_where(Expr::col(("d", "uploaded_by")).equals(("v", "uploaded_by")))
            .and_where(Expr::col(("v", "version")).eq(1))
            .and_where(allowed_source())
            .take()
    }

    #[test]
    fn discovery_and_lease_scope_require_the_same_worker_and_upload() {
        for query in [uploader("scan_login"), scope("scan_login")] {
            let sql = query.to_string(sea_query::PostgresQueryBuilder);
            for guard in [
                "SESSION_USER",
                "'scan_login'",
                "CURRENT_USER",
                "'service_role'",
                "'role'",
                "luminovia.scan_installation",
                "luminovia.scan_doc",
                "luminovia.scan_version",
            ] {
                assert!(sql.contains(guard), "missing worker constraint {guard}");
            }
        }
    }
}
#[path = "paper_dao.rs"]
mod paper_dao;
#[path = "write_dao.rs"]
mod write_dao;

#[path = "authorized_dao.rs"]
mod authorized_dao;
mod facts {
    use super::{column, existence_query};
    use sea_query::JoinType::{InnerJoin, LeftJoin};
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Asterisk, Expr, ExprTrait, Func, Query, SelectStatement};

    fn user_roles() -> SelectStatement {
        existence_query("public", "user_roles", "u")
            .and_where(column("u", "user_id").equals(("w", "actor")))
            .take()
    }
    fn roles(q: &mut SelectStatement) {
        let manager = user_roles()
            .join_as(
                InnerJoin,
                ("public", "role_permissions"),
                "p",
                column("p", "role").equals(("u", "role")),
            )
            .and_where(column("p", "permission").eq("courses.manage"))
            .and_where(column("u", "role").is_in([
                "owner",
                "admin",
                "management",
                "lecturer",
                "senior_lecturer",
                "client",
            ]))
            .take();
        let client = user_roles()
            .join_as(
                InnerJoin,
                ("public", "client_organisation_memberships"),
                "c",
                column("c", "user_id").equals(("u", "user_id")),
            )
            .and_where(column("u", "role").eq("client"))
            .and_where(column("c", "organisation_id").equals(("r", "organisation_id")))
            .and_where(column("c", "removed_at").is_null())
            .take();
        let mixed = user_roles()
            .and_where(column("u", "role").is_in(["management", "lecturer", "senior_lecturer"]))
            .take();
        let lecturer = user_roles()
            .and_where(column("u", "role").is_in(["lecturer", "senior_lecturer"]))
            .take();
        let blocked = existence_query("private", "company_lecturer_blocks", "b")
            .and_where(column("b", "lecturer_id").equals(("w", "actor")))
            .and_where(column("b", "organisation_id").equals(("r", "organisation_id")))
            .and_where(column("b", "blocked"))
            .take();
        let instructor = existence_query("private", "academy_course_instructors", "x")
            .and_where(column("x", "claim_id").equals(("c", "id")))
            .and_where(column("x", "course_id").equals(("w", "run_id")))
            .and_where(column("x", "instructor_id").equals(("w", "actor")))
            .and_where(column("x", "released_at").is_null())
            .take();
        let claim = existence_query("public", "job_claims", "c")
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                column("j", "id").equals(("c", "job_id")),
            )
            .and_where(column("c", "lecturer_id").equals(("w", "actor")))
            .and_where(column("j", "course_run_id").equals(("w", "run_id")))
            .and_where(column("c", "status").eq("confirmed"))
            .and_where(
                column("w", "edition")
                    .eq("internal")
                    .or(Expr::exists(instructor)),
            )
            .take();
        let learner = user_roles()
            .join_as(
                InnerJoin,
                ("private", "company_participant_memberships"),
                "m",
                column("m", "user_id").equals(("u", "user_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "course_enrolments"),
                "e",
                column("e", "user_id")
                    .equals(("u", "user_id"))
                    .and(column("e", "course_run_id").equals(("w", "run_id"))),
            )
            .and_where(column("u", "role").eq("participant"))
            .and_where(column("m", "organisation_id").equals(("r", "organisation_id")))
            .and_where(column("m", "status").eq("active"))
            .and_where(column("e", "status").is_in(["enrolled", "completed"]))
            .and_where(
                column("w", "kind")
                    .eq("chat")
                    .or(column("e", "status").eq("enrolled")),
            )
            .take();
        q.expr_as(Expr::exists(manager), "manager")
            .expr_as(Expr::exists(client), "client")
            .expr_as(Expr::exists(mixed), "mixed")
            .expr_as(
                Expr::exists(lecturer)
                    .and(Expr::exists(blocked).not())
                    .and(Expr::exists(claim)),
                "teacher",
            )
            .expr_as(Expr::exists(learner), "learner");
    }
    pub(super) fn statement() -> SelectStatement {
        let company = existence_query("private", "company_premium_settings", "p")
            .and_where(column("p", "organisation_id").equals(("r", "organisation_id")))
            .and_where(column("p", "enabled"))
            .and_where(column("p", "activation"))
            .take();
        let modules = column("l", "terms")
            .binary(PgBinOper::GetJsonField, "modules")
            .eq(Expr::val(r#"["lms"]"#).cast_as("jsonb"));
        let premium = Expr::case(column("w", "edition").eq("internal"), Expr::exists(company))
            .finally(Func::coalesce([modules, Expr::val(false)]));
        let setup = existence_query("private", "account_password_setup", "pw")
            .and_where(column("pw", "user_id").equals(("w", "actor")))
            .take();
        let platform = existence_query("private", "platform_lms_settings", "s")
            .and_where(column("s", "singleton"))
            .and_where(column("s", "enabled"))
            .take();
        let portfolio = column("w", "kind").eq("portfolio_evidence");
        let legacy = column("w", "purpose")
            .is_null()
            .and(portfolio.clone().or(Expr::exists(platform)));
        let now = || Func::cust("statement_timestamp");
        let academy = column("l", "starts_at")
            .lte(now())
            .and(column("l", "expires_at").gt(now()))
            .and(
                column("l", "terms")
                    .binary(PgBinOper::CastJsonField, "release_commit")
                    .eq(column("a", "release_commit")),
            )
            .and(
                column("w", "purpose")
                    .is_null()
                    .or(column("w", "release_commit").equals(("a", "release_commit"))),
            );
        let operations = existence_query("private", "deletion_operations", "op")
            .and_where(
                column("op", "kind")
                    .eq("document")
                    .and(column("op", "target_id").equals(("w", "document_id")))
                    .or(column("op", "status").ne("completed").and(
                        column("op", "kind")
                            .eq("account")
                            .and(column("op", "target_id").equals(("w", "actor")))
                            .or(column("op", "kind")
                                .eq("chat_room")
                                .and(column("op", "target_id").equals(("w", "room_id")))),
                    )),
            )
            .take();
        let fences = existence_query("public", "document_versions", "v")
            .join_as(
                InnerJoin,
                ("private", "deletion_storage_fences"),
                "f",
                column("f", "path").equals(("v", "object_path")),
            )
            .and_where(column("v", "document_id").equals(("w", "document_id")))
            .and_where(column("f", "bucket").is_in(["portal-clean", "portal-quarantine"]))
            .take();
        let mut q = Query::select();
        q.column(("w", Asterisk)).column(("r", "organisation_id"));
        roles(&mut q);
        q.expr_as(
            column("user_account", "email_confirmed_at").is_not_null(),
            "verified",
        )
        .expr_as(premium, "premium")
        .from_as(("private", "learning_worker_scope"), "w")
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            column("p", "id")
                .equals(("w", "actor"))
                .and(column("p", "active")),
        )
        .join_as(
            InnerJoin,
            ("auth", "users"),
            "user_account",
            column("user_account", "id").equals(("w", "actor")),
        )
        .join_as(
            LeftJoin,
            ("public", "course_runs"),
            "r",
            column("r", "id").equals(("w", "run_id")),
        )
        .join_as(
            LeftJoin,
            ("public", "organisations"),
            "o",
            column("o", "id").equals(("r", "organisation_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "installation_verified_licence"),
            "l",
            column("l", "installation_id").equals(("w", "installation_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "academy_course_access"),
            "a",
            column("a", "installation_id").equals(("w", "installation_id")),
        )
        .and_where(column("w", "expected_sha256").is_not_null())
        .and_where(Expr::exists(setup).not())
        .and_where(
            portfolio.or(column("o", "id")
                .is_not_null()
                .and(column("r", "archived_at").is_null())
                .and(column("o", "archived_at").is_null())),
        )
        .and_where(Into::<Expr>::into(
            Expr::case(column("w", "edition").eq("internal"), legacy).finally(academy),
        ))
        .and_where(Expr::exists(operations).not())
        .and_where(Expr::exists(fences).not())
        .take()
    }
}
mod submission_gate {
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query};

    /// Authorization for the participant submission branch. The window key pins
    /// the complete selected row so a later scan cannot reuse a stale window.
    pub(super) fn allowed() -> Expr {
        let window = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "learning_worker_window"), "win")
            .and_where(Expr::col(("win", "version_id")).equals(("w", "version_id")))
            .and_where(Expr::col(("win", "actor")).equals(("w", "actor")))
            .and_where(Expr::col(("win", "run_id")).equals(("w", "run_id")))
            .and_where(
                Expr::col("win")
                    .cast_as("text")
                    .eq(crate::commands::setting("luminovia.scan_window_key")),
            )
            .and_where(
                Expr::from(Func::cust("clock_timestamp")).gte(
                    Expr::from(
                        Func::cust("NULLIF")
                            .arg(crate::commands::setting("luminovia.scan_opens"))
                            .arg(""),
                    )
                    .cast_as("timestamptz"),
                ),
            )
            .and_where(
                Expr::from(Func::cust("clock_timestamp")).lt(Expr::from(
                    Func::cust("NULLIF")
                        .arg(crate::commands::setting("luminovia.scan_closes"))
                        .arg(""),
                )
                .cast_as("timestamptz")),
            )
            .take();

        let deleting = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "deletion_operations"), "op")
                .and_where(
                    Expr::col(("op", "kind"))
                        .eq("document")
                        .and(Expr::col(("op", "target_id")).equals(("d", "id")))
                        .or(Expr::col(("op", "kind"))
                            .eq("account")
                            .and(Expr::col(("op", "status")).ne("completed"))
                            .and(Expr::col(("op", "target_id")).is_in([
                                Expr::col(("d", "owner_id")),
                                Expr::col(("d", "uploaded_by")),
                            ]))),
                )
                .take(),
        );
        let fenced = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "document_versions"), "stored")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "deletion_storage_fences"),
                    "f",
                    Expr::col(("f", "path")).equals(("stored", "object_path")),
                )
                .and_where(Expr::col(("stored", "document_id")).equals(("d", "id")))
                .and_where(Expr::col(("f", "bucket")).is_in(["portal-clean", "portal-quarantine"]))
                .take(),
        );

        let paper = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_exam_documents"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id")).equals(("p", "version_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id")).equals(("v", "document_id")),
            )
            .and_where(
                Expr::col(("p", "id")).eq(crate::commands::setting_uuid("luminovia.scan_paper")),
            )
            .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
            .and_where(Expr::col(("p", "run_id")).equals(("w", "run_id")))
            .and_where(Expr::col(("p", "audience")).eq("students"))
            .and_where(Expr::col(("p", "removed_at")).is_null())
            .and_where(Expr::col(("v", "status")).eq("clean"))
            .and_where(Expr::col(("v", "sha256")).is_not_null())
            .and_where(Expr::col(("d", "deleted_at")).is_null())
            .and_where(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("public", "document_versions"), "later")
                        .join_as(
                            JoinType::InnerJoin,
                            ("private", "course_exam_documents"),
                            "newer",
                            Expr::col(("newer", "version_id")).equals(("later", "id")),
                        )
                        .and_where(Expr::col(("later", "document_id")).equals(("d", "id")))
                        .and_where(Expr::col(("later", "version")).gt(Expr::col(("v", "version"))))
                        .and_where(Expr::col(("newer", "run_id")).equals(("w", "run_id")))
                        .and_where(Expr::col(("newer", "audience")).eq("students"))
                        .take(),
                )
                .not(),
            )
            .and_where(deleting.not())
            .and_where(fenced.not())
            .take();

        Expr::exists(window).and(
            Expr::col(("w", "assignment_id"))
                .is_not_null()
                .or(Expr::col(("w", "is_exam")).not())
                .or(Expr::exists(paper)),
        )
    }
}
#[path = "window_dao.rs"]
mod window_dao;
mod window_versions {
    //! Assignment, review, and exam version pins for learning scan windows.
    use sea_query::{
        CommonTableExpression, Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType,
        WithClause,
    };

    pub(super) fn statement() -> SelectStatement {
        let target = Query::select()
            .columns([
                ("w", "actor"),
                ("w", "run_id"),
                ("w", "assignment_id"),
                ("w", "is_exam"),
            ])
            .expr_as(Expr::col(("g", "id")), "team")
            .from_as(("private", "learning_worker_facts"), "w")
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_assignment_team_members"),
                "m",
                Expr::col(("m", "assignment_id"))
                    .equals(("w", "assignment_id"))
                    .and(Expr::col(("m", "user_id")).equals(("w", "actor"))),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_assignment_teams"),
                "g",
                Expr::col(("g", "id")).equals(("m", "team_id")),
            )
            .and_where(Expr::col(("w", "kind")).eq("participant_submission"))
            .and_where(Expr::col(("w", "premium")))
            .and_where(Expr::col(("w", "verified")))
            .and_where(Expr::col(("w", "learner")))
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "course_submissions"), "t")
                    .and_where(Expr::col(("t", "version_id")).equals(("w", "version_id")))
                    .and_where(Expr::col(("t", "withdrawn_at")).is_null())
                    .take(),
            ))
            .take();
        let null_uuid = Expr::val(Option::<String>::None).cast_as("uuid");
        let null_int = Expr::val(Option::<i32>::None).cast_as("integer");
        let mut q = Query::select()
            .expr_as(Expr::val("extension").cast_as("text"), "kind")
            .expr_as(Expr::col(("x", "version")), "revision")
            .expr_as(null_uuid.clone(), "attempt_id")
            .expr_as(null_int.clone(), "review")
            .from_as("target", "w")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_assignment_extensions"),
                "x",
                Expr::col(("x", "assignment_id"))
                    .equals(("w", "assignment_id"))
                    .and(Expr::col(("x", "user_id")).equals(("w", "actor"))),
            )
            .take();
        q.union(
            UnionType::All,
            Query::select()
                .expr(Expr::val("attempt").cast_as("text"))
                .expr(Expr::col(("t", "attempt_no")))
                .expr(Expr::col(("t", "id")))
                .expr(Expr::col(("r", "version")))
                .from_as("target", "w")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "course_assignment_attempts"),
                    "t",
                    Expr::col(("t", "assignment_id"))
                        .equals(("w", "assignment_id"))
                        .and(
                            Expr::col(("t", "team_id"))
                                .equals(("w", "team"))
                                .or(Expr::col(("w", "team"))
                                    .is_null()
                                    .and(Expr::col(("t", "team_id")).is_null())
                                    .and(Expr::col(("t", "user_id")).equals(("w", "actor")))),
                        ),
                )
                .join_as(
                    JoinType::LeftJoin,
                    ("private", "course_assignment_reviews"),
                    "r",
                    Expr::col(("r", "attempt_id"))
                        .equals(("t", "id"))
                        .and(Expr::col(("r", "state")).ne("draft")),
                )
                .take(),
        );
        q.union(
            UnionType::All,
            Query::select()
                .expr(Expr::val("allowance").cast_as("text"))
                .expr(Expr::col(("x", "revision")))
                .expr(null_uuid)
                .expr(null_int)
                .from_as("target", "w")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "course_exam_time_revisions"),
                    "x",
                    Expr::col(("x", "run_id"))
                        .equals(("w", "run_id"))
                        .and(Expr::col(("x", "participant_id")).equals(("w", "actor"))),
                )
                .and_where(
                    Expr::col(("w", "is_exam")).and(Expr::col(("w", "assignment_id")).is_null()),
                )
                .take(),
        );
        let cte = CommonTableExpression::new()
            .table_name("target")
            .query(target)
            .to_owned();
        q.with_cte(WithClause::new().cte(cte).to_owned()).take()
    }
}
use sea_query::{Expr, Query, SelectStatement};

fn column(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}
fn existence_query(
    schema: &'static str,
    table: &'static str,
    alias: &'static str,
) -> SelectStatement {
    Query::select()
        .expr(1)
        .from_as((schema, table), alias)
        .take()
}

pub(crate) fn service_views(out: &mut impl Write, login: &str) -> io::Result<()> {
    crate::worker_login::validate_login(login)?;
    let uploader = intake::uploader(login).to_string(sea_query::PostgresQueryBuilder);
    writeln!(out,"create or replace view private.scan_worker_uploader with (security_barrier=true) as {uploader};
 revoke all on private.scan_worker_uploader from public,anon,authenticated,service_role;
 grant select on private.scan_worker_uploader to service_role;")?;
    for (name, query) in [
        ("scope", intake::scope(login)),
        ("facts", facts::statement()),
        ("window_versions", window_versions::statement()),
        ("window", window_dao::statement()),
        ("paper_versions", paper_dao::statement()),
        ("authorized", authorized_dao::statement()),
    ] {
        let query = query.to_string(sea_query::PostgresQueryBuilder);
        writeln!(out,"create or replace view private.learning_worker_{name} with (security_barrier=true) as {query};
 revoke all on private.learning_worker_{name} from public,anon,authenticated,service_role;
 grant select on private.learning_worker_{name} to service_role;")?;
    }
    for write_dao::Access {
        name,
        query,
        grants: permissions,
    } in write_dao::definitions()
    {
        let query = query.to_string(sea_query::PostgresQueryBuilder);
        writeln!(
            out,
            "create or replace view private.learning_worker_{name} with (security_barrier=true) as
 {query} with local check option;
 revoke all on private.learning_worker_{name} from public,anon,authenticated,service_role;
 grant {permissions} on private.learning_worker_{name} to service_role;"
        )?;
    }
    super::super::file_worker::version_guards(
        out,
        "learning_worker_version",
        "learning_worker_version_guards",
    )
}
