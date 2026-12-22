//! Course, role and learner constraints are applied before any row is returned.
//! Policy changes and closeout use disjoint write capabilities.
use super::Projection;
mod closeout {
    //! Aggregate closeout facts for completion and activity reporting.
    use sea_query::{
        CommonTableExpression, Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType,
        WithClause,
    };

    pub(super) fn progress_closeout_facts() -> SelectStatement {
        let scope = Query::select()
            .column("id")
            .from(("private", "progress_context"))
            .and_where(
                Expr::col("route").is_in(["/rpc/course_closeout", "/rpc/confirm_course_closeout"]),
            )
            .take();
        let members = Query::select()
            .columns([("m", "user_id"), ("m", "name")])
            .expr_as(Expr::col(("c", "id")), "run_id")
            .from_as("scope", "c")
            .join_as(
                JoinType::CrossJoin,
                ("private", "progress_members"),
                "m",
                Expr::val(true),
            )
            .take();
        let quiz = Query::select()
            .columns([("q", "run_id"), ("q", "version")])
            .from_as("scope", "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_quizzes"),
                "q",
                Expr::col(("q", "run_id")).equals(("c", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_quiz_versions"),
                "v",
                Expr::col(("v", "run_id"))
                    .equals(("q", "run_id"))
                    .and(Expr::col(("v", "version")).equals(("q", "version"))),
            )
            .and_where(Expr::col(("v", "published")))
            .take();
        let null_uuid = Expr::val(Option::<String>::None).cast_as("uuid");
        let null_text = Expr::val(Option::<String>::None).cast_as("text");
        let mut result = Query::select()
            .expr_as(Expr::val("person").cast_as("text"), "kind")
            .columns([("m", "user_id"), ("m", "name")])
            .from_as("members", "m")
            .take();
        result.union(
            UnionType::All,
            Query::select()
                .expr(Expr::val("exam").cast_as("text"))
                .expr(null_uuid.clone())
                .expr(null_text.clone())
                .from_as("scope", "c")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "course_timed_exams"),
                    "e",
                    Expr::col(("e", "run_id")).equals(("c", "id")),
                )
                .take(),
        );
        result.union(
            UnionType::All,
            Query::select()
                .expr(Expr::val("scored").cast_as("text"))
                .column(("m", "user_id"))
                .expr(null_text.clone())
                .from_as("members", "m")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "course_exam_results"),
                    "e",
                    Expr::col(("e", "run_id"))
                        .equals(("m", "run_id"))
                        .and(Expr::col(("e", "participant_id")).equals(("m", "user_id"))),
                )
                .and_where(Expr::col(("e", "score")).is_not_null())
                .take(),
        );
        result.union(
            UnionType::All,
            Query::select()
                .expr(Expr::val("quiz").cast_as("text"))
                .expr(null_uuid.clone())
                .expr(null_text.clone())
                .from_as("quiz", "q")
                .take(),
        );
        result.union(
            UnionType::All,
            Query::select()
                .expr(Expr::val("attempted").cast_as("text"))
                .column(("m", "user_id"))
                .expr(null_text.clone())
                .from_as("members", "m")
                .join_as(
                    JoinType::InnerJoin,
                    "quiz",
                    "q",
                    Expr::col(("q", "run_id")).equals(("m", "run_id")),
                )
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "course_quiz_attempts"),
                    "a",
                    Expr::col(("a", "run_id")).equals(("q", "run_id")).and(
                        Expr::col(("a", "user_id"))
                            .equals(("m", "user_id"))
                            .and(Expr::col(("a", "quiz_version")).equals(("q", "version"))),
                    ),
                )
                .distinct()
                .take(),
        );
        result.union(
            UnionType::All,
            Query::select()
                .expr(Expr::val("submissions").cast_as("text"))
                .expr(null_uuid.clone())
                .expr(null_text.clone())
                .from_as("scope", "c")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "course_submission_settings"),
                    "x",
                    Expr::col(("x", "run_id")).equals(("c", "id")),
                )
                .and_where(Expr::col(("x", "enabled")))
                .take(),
        );
        result.union(
            UnionType::All,
            Query::select()
                .expr(Expr::val("submitted").cast_as("text"))
                .column(("m", "user_id"))
                .expr(null_text)
                .from_as("members", "m")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "course_submissions"),
                    "s",
                    Expr::col(("s", "run_id")).equals(("m", "run_id")),
                )
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "document_versions"),
                    "v",
                    Expr::col(("v", "id"))
                        .equals(("s", "version_id"))
                        .and(Expr::col(("v", "status")).eq("clean")),
                )
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "documents"),
                    "d",
                    Expr::col(("d", "id"))
                        .equals(("v", "document_id"))
                        .and(Expr::col(("d", "deleted_at")).is_null())
                        .and(Expr::col(("d", "owner_id")).equals(("m", "user_id"))),
                )
                .and_where(Expr::col(("s", "withdrawn_at")).is_null())
                .and_where(Expr::col(("s", "is_exam")).eq(false))
                .distinct()
                .take(),
        );
        let cte = |name, query| {
            CommonTableExpression::new()
                .table_name(name)
                .query(query)
                .to_owned()
        };
        result
            .with_cte(
                WithClause::new()
                    .cte(cte("scope", scope))
                    .cte(cte("members", members))
                    .cte(cte("quiz", quiz))
                    .to_owned(),
            )
            .take()
    }
}
mod details {
    use crate::commands::scalar_field;
    use sea_query::JoinType::{InnerJoin, LeftJoin};
    use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

    fn context() -> SelectStatement {
        Query::select()
            .from_as(("private", "progress_context"), "c")
            .take()
    }
    fn completion_route() -> Expr {
        Expr::col(("c", "route")).eq("/rpc/course_completion_status")
    }
    fn policy_route() -> Expr {
        Expr::col(("c", "route")).is_in([
            "/rpc/course_completion_policy",
            "/rpc/course_completion_policy_action",
        ])
    }
    pub(super) fn progress_sessions() -> SelectStatement {
        context()
            .columns([("s", "id"), ("s", "starts_at"), ("s", "ends_at")])
            .join_as(
                InnerJoin,
                ("public", "course_sessions"),
                "s",
                Expr::col(("s", "course_run_id")).equals(("c", "id")),
            )
            .take()
    }
    pub(super) fn progress_marks() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("s", "id")), "session_id")
            .columns([
                ("s", "ends_at"),
                ("m", "user_id"),
                ("a", "state"),
                ("a", "register_status"),
                ("a", "minutes"),
                ("a", "updated_at"),
            ])
            .from_as(("private", "progress_sessions"), "s")
            .join_as(
                InnerJoin,
                ("private", "course_attendance"),
                "a",
                Expr::col(("a", "session_id")).equals(("s", "id")),
            )
            .join_as(
                InnerJoin,
                ("private", "progress_members"),
                "m",
                Expr::col(("m", "user_id")).equals(("a", "user_id")),
            )
            .take()
    }
    pub(super) fn progress_scores() -> SelectStatement {
        let sessions = Query::select()
            .expr(1)
            .from(("private", "progress_sessions"))
            .take();
        let pending = sessions
            .clone()
            .and_where(Expr::col("ends_at").gte(Func::cust("statement_timestamp")))
            .take();
        context()
            .columns([("e", "subject_id"), ("e", "score")])
            .join_as(
                InnerJoin,
                ("private", "course_evaluations"),
                "e",
                Expr::col(("e", "run_id"))
                    .equals(("c", "id"))
                    .and(Expr::col(("e", "subject_kind")).eq("lecturer")),
            )
            .and_where(Expr::col(("c", "premium")))
            .and_where(Expr::col(("c", "internal")))
            .and_where(Expr::col(("c", "manager")).or(Expr::col(("c", "client"))))
            .and_where(Expr::col(("c", "route")).is_in([
                "/rpc/course_statistics",
                "/rpc/course_statistics_with_attendance_filter",
            ]))
            .and_where(Expr::exists(sessions))
            .and_where(Expr::exists(pending).not())
            .take()
    }
    pub(super) fn progress_policies() -> SelectStatement {
        context()
            .column(("p", sea_query::Asterisk))
            .join_as(
                InnerJoin,
                ("private", "course_completion_policies"),
                "p",
                Expr::col(("p", "run_id")).equals(("c", "id")),
            )
            .and_where(policy_route().or(completion_route().and(
                Expr::col(("p", "version")).eq(scalar_field("progress_subject", "policy_version")),
            )))
            .take()
    }
    pub(super) fn progress_assignments() -> SelectStatement {
        context()
            .columns([("a", "id"), ("d", "title")])
            .join_as(
                InnerJoin,
                ("private", "course_assignments"),
                "a",
                Expr::col(("a", "run_id")).equals(("c", "id")),
            )
            .join_as(
                InnerJoin,
                ("private", "course_assignment_definitions"),
                "d",
                Expr::col(("d", "assignment_id"))
                    .equals(("a", "id"))
                    .and(Expr::col(("d", "version")).equals(("a", "published_version"))),
            )
            .and_where(
                policy_route().or(completion_route().and(
                    Expr::col(("a", "id")).in_subquery(
                        Query::select()
                            .column("assignment_id")
                            .from(("private", "progress_policies"))
                            .take(),
                    ),
                )),
            )
            .take()
    }
    pub(super) fn progress_framework() -> SelectStatement {
        let pinned = Expr::col(("p", "revision")).in_subquery(
            Query::select()
                .column("competency_pin")
                .from(("private", "progress_policies"))
                .take(),
        );
        context()
            .column(("p", "revision"))
            .expr_as(
                Expr::case(
                    Expr::col(("c", "route"))
                        .ne("/rpc/course_completion_status")
                        .or(pinned),
                    Expr::col(("d", "content")),
                ),
                "content",
            )
            .join_as(
                InnerJoin,
                ("private", "lms_course_competency_pins"),
                "p",
                Expr::col(("p", "run_id")).equals(("c", "id")),
            )
            .join_as(
                LeftJoin,
                ("private", "lms_competency_frameworks"),
                "h",
                Expr::col(("h", "id"))
                    .equals(("p", "framework_id"))
                    .and(Expr::col(("h", "organisation_id")).equals(("c", "organisation_id"))),
            )
            .join_as(
                LeftJoin,
                ("private", "lms_competency_framework_revisions"),
                "d",
                Expr::col(("d", "framework_id"))
                    .equals(("h", "id"))
                    .and(Expr::col(("d", "revision")).equals(("p", "framework_revision"))),
            )
            .and_where(policy_route().or(completion_route()))
            .take()
    }
    pub(super) fn progress_certificates() -> SelectStatement {
        Query::select()
            .columns([("t", "user_id"), ("t", "revoked_at")])
            .from_as(("private", "progress_subject"), "s")
            .join_as(
                InnerJoin,
                ("private", "course_completion_records"),
                "t",
                Expr::col(("t", "run_id"))
                    .equals(("s", "run_id"))
                    .and(Expr::col(("t", "user_id")).equals(("s", "user_id"))),
            )
            .take()
    }
    pub(super) fn progress_decisions() -> SelectStatement {
        Query::select()
            .columns([
                ("d", "policy_version"),
                ("d", "revision"),
                ("d", "requirement"),
                ("d", "accepted"),
            ])
            .from_as(("private", "progress_subject"), "s")
            .join_as(
                InnerJoin,
                ("private", "course_completion_verifications"),
                "d",
                Expr::col(("d", "run_id"))
                    .equals(("s", "run_id"))
                    .and(Expr::col(("d", "user_id")).equals(("s", "user_id")))
                    .and(Expr::col(("d", "policy_version")).equals(("s", "policy_version"))),
            )
            .take()
    }
}
mod facts {
    //! Progress competency, review, quiz and follow-up facts.
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn progress_levels() -> SelectStatement {
        Query::select()
            .columns([("d", "level_id"), ("d", "revision")])
            .from_as(("private", "progress_subject"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "progress_policies"),
                "p",
                Expr::col(("p", "version")).equals(("s", "policy_version")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "lms_competency_decisions"),
                "d",
                Expr::col(("d", "run_id")).equals(("s", "run_id")).and(
                    Expr::col(("d", "user_id")).equals(("s", "user_id")).and(
                        Expr::col(("d", "pin_revision"))
                            .equals(("p", "competency_pin"))
                            .and(Expr::col(("d", "competency_id")).equals(("p", "competency_id"))),
                    ),
                ),
            )
            .take()
    }
    pub(super) fn progress_review_facts() -> SelectStatement {
        Query::select()
            .columns([
                ("a", "id"),
                ("a", "attempt_no"),
                ("r", "state"),
                ("r", "version"),
            ])
            .from_as(("private", "progress_subject"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "progress_policies"),
                "p",
                Expr::col(("p", "version")).equals(("s", "policy_version")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_assignment_attempts"),
                "a",
                Expr::col(("a", "assignment_id"))
                    .equals(("p", "assignment_id"))
                    .and(
                        Expr::col(("a", "team_id"))
                            .is_null()
                            .and(Expr::col(("a", "user_id")).equals(("s", "user_id")))
                            .or(Expr::col(("s", "active")).and(Expr::exists(
                                Query::select()
                                    .expr(Expr::val(1))
                                    .from_as(("private", "course_assignment_team_members"), "m")
                                    .and_where(Expr::col(("m", "team_id")).equals(("a", "team_id")))
                                    .and_where(
                                        Expr::col(("m", "assignment_id"))
                                            .equals(("a", "assignment_id")),
                                    )
                                    .and_where(Expr::col(("m", "user_id")).equals(("s", "user_id")))
                                    .take(),
                            ))),
                    ),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_assignment_reviews"),
                "r",
                Expr::col(("r", "attempt_id"))
                    .equals(("a", "id"))
                    .and(Expr::col(("r", "state")).ne("draft")),
            )
            .take()
    }
    pub(super) fn progress_quiz_attempts() -> SelectStatement {
        Query::select()
            .columns([("q", "version"), ("a", "passed")])
            .from_as(("private", "progress_subject"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_quizzes"),
                "q",
                Expr::col(("q", "run_id")).equals(("s", "run_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_quiz_versions"),
                "v",
                Expr::col(("v", "run_id")).equals(("q", "run_id")).and(
                    Expr::col(("v", "version"))
                        .equals(("q", "version"))
                        .and(Expr::col(("v", "published"))),
                ),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_quiz_attempts"),
                "a",
                Expr::col(("a", "run_id")).equals(("q", "run_id")).and(
                    Expr::col(("a", "quiz_version"))
                        .equals(("q", "version"))
                        .and(Expr::col(("a", "user_id")).equals(("s", "user_id"))),
                ),
            )
            .take()
    }
    pub(super) fn progress_followups() -> SelectStatement {
        Query::select()
            .columns([("t", "id"), ("t", "title")])
            .expr_as(Expr::col(("p", "title")), "course_title")
            .columns([
                ("t", "state"),
                ("t", "due_at"),
                ("t", "time_zone"),
                ("t", "created_at"),
            ])
            .from_as(("private", "work_closeout"), "w")
            .join_as(
                JoinType::InnerJoin,
                ("private", "work_visible"),
                "t",
                Expr::col(("t", "id")).equals(("w", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("w", "run_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_templates"),
                "p",
                Expr::col(("p", "id")).equals(("r", "template_id")),
            )
            .and_where(crate::commands::path().eq("/rpc/course_closeout_followups"))
            .and_where(Expr::col(("t", "state")).is_in(["open", "doing"]))
            .take()
    }
}
mod scope {
    use crate::{
        commands::{path, setting_uuid, uid},
        reader_scope::grant,
    };
    use sea_query::{Asterisk, Expr, ExprTrait, Func, JoinType::InnerJoin, Query, SelectStatement};

    const STATUS: &str = "/rpc/course_completion_status";
    const ACTION: &str = "/rpc/course_completion_policy_action";
    const COMPLETION: [&str; 3] = [STATUS, ACTION, "/rpc/course_completion_policy"];

    fn exists(table: (&'static str, &'static str), alias: &'static str, predicate: Expr) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(table, alias)
                .and_where(predicate)
                .take(),
        )
    }
    fn now() -> Expr {
        Func::cust("pg_catalog.statement_timestamp").into()
    }
    fn internal() -> Expr {
        Expr::col(("i", "edition")).eq("internal")
    }
    fn premium() -> Expr {
        let company = exists(
            ("private", "profile_premium"),
            "premium",
            Expr::col(("premium", "id")).equals(("s", "organisation_id")),
        );
        let modules = Expr::col(("i", "modules")).eq(Expr::val(r#"["lms"]"#).cast_as("jsonb"));
        let licensed = internal()
            .not()
            .and(Expr::col(("i", "licensed_release")).equals(("i", "installed_release")))
            .and(Expr::col(("i", "starts_at")).lte(now()))
            .and(now().lt(Expr::col(("i", "grace_until"))))
            .and(Func::coalesce([modules, Expr::val(false)]));
        internal().and(company).or(licensed)
    }
    pub(super) fn progress_scope() -> SelectStatement {
        let route = Expr::case(
            path().is_in([
                "/rpc/course_workspace_action",
                "/rpc/academy_learning_action",
            ]),
            STATUS,
        )
        .finally(path());
        let staff = exists(
            ("private", "reader_roles"),
            "roles",
            Expr::col(("roles", "role")).is_in([
                "admin",
                "owner",
                "management",
                "senior_lecturer",
                "lecturer",
            ]),
        );
        let fenced = exists(
            ("private", "reader_fenced_runs"),
            "f",
            Expr::col(("f", "id")).equals(("s", "id")),
        );
        Query::select()
            .columns(
                [
                    "id",
                    "organisation_id",
                    "manager",
                    "teacher",
                    "client",
                    "learner",
                ]
                .map(|f| ("s", f)),
            )
            .expr_as(uid(), "actor")
            .expr_as(setting_uuid("luminovia.progress_user"), "subject")
            .expr_as(route, "route")
            .expr_as(internal(), "internal")
            .expr_as(
                internal().or(now().lt(Expr::col(("i", "expires_at")))),
                "writable",
            )
            .expr_as(premium(), "premium")
            .expr_as(grant("jobs.manage"), "jobs")
            .expr_as(staff, "staff")
            .columns([("t", "title"), ("r", "time_zone")])
            .expr_as(Expr::col(("p", "locale")).cast_as("text"), "locale")
            .from_as(("private", "delivery_scope"), "s")
            .join_as(
                InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("s", "id")),
            )
            .join_as(
                InnerJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).eq(uid()),
            )
            .join_as(
                InnerJoin,
                ("private", "reader_installation"),
                "i",
                Expr::val(true),
            )
            .and_where(Expr::col(("s", "id")).eq(setting_uuid("luminovia.progress_run")))
            .and_where(
                Expr::col(("s", "manager"))
                    .or(Expr::col(("s", "teacher")))
                    .or(Expr::col(("s", "client")))
                    .or(Expr::col(("s", "learner"))),
            )
            .and_where(internal().not().or(Expr::col(("i", "enabled"))))
            .and_where(fenced.not())
            .take()
    }
    pub(super) fn progress_context() -> SelectStatement {
        let s = |field: &'static str| Expr::col(("s", field));
        let stats = s("route")
            .is_in([
                "/rpc/course_statistics",
                "/rpc/course_statistics_with_attendance_filter",
            ])
            .and(s("internal"))
            .and(s("manager").or(s("client")));
        let closeout = s("route")
            .is_in(["/rpc/course_closeout", "/rpc/confirm_course_closeout"])
            .and(s("internal"))
            .and(s("manager"))
            .and(s("premium"))
            .and(s("route").eq("/rpc/course_closeout").or(s("jobs")));
        let own = s("route")
            .eq(STATUS)
            .and(s("learner"))
            .and(s("subject").equals(("s", "actor")));
        let active = exists(
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("s", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        );
        let completion = s("route")
            .is_in(COMPLETION)
            .and(s("premium"))
            .and(s("manager").or(s("teacher")).or(own))
            .and(s("route").ne(ACTION).or(s("writable")))
            .and(active);
        Query::select()
            .column(("s", Asterisk))
            .from_as(("private", "progress_scope"), "s")
            .and_where(stats.or(closeout).or(completion))
            .take()
    }
    pub(super) fn progress_members() -> SelectStatement {
        let participant = exists(
            ("public", "user_roles"),
            "u",
            Expr::col(("u", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("u", "role")).eq("participant")),
        );
        let membership = exists(
            ("private", "company_participant_memberships"),
            "m",
            Expr::col(("m", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("m", "organisation_id")).equals(("c", "organisation_id")))
                .and(Expr::col(("m", "status")).eq("active")),
        );
        let active = Expr::col(("p", "active")).and(participant).and(membership);
        Query::select()
            .column(("e", "user_id"))
            .expr_as(Expr::col(("p", "display_name")), "name")
            .column(("e", "status"))
            .expr_as(
                Expr::col(("e", "course_completion_policy_version")),
                "policy_version",
            )
            .expr_as(active.clone(), "active")
            .from_as(("private", "progress_context"), "c")
            .join_as(
                InnerJoin,
                ("public", "course_enrolments"),
                "e",
                Expr::col(("e", "course_run_id"))
                    .equals(("c", "id"))
                    .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
            )
            .join_as(
                InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("e", "user_id")),
            )
            .and_where(
                Expr::col(("c", "route"))
                    .is_not_in(COMPLETION)
                    .or(Expr::col(("p", "id")).equals(("c", "subject"))),
            )
            .and_where(Expr::col(("c", "manager")).or(active))
            .take()
    }
    pub(super) fn progress_subject() -> SelectStatement {
        Query::select()
            .columns(["user_id", "status", "policy_version", "active"].map(|f| ("m", f)))
            .expr_as(Expr::col(("c", "id")), "run_id")
            .from_as(("private", "progress_context"), "c")
            .join_as(
                InnerJoin,
                ("private", "progress_members"),
                "m",
                Expr::col(("m", "user_id")).equals(("c", "subject")),
            )
            .and_where(Expr::col(("c", "route")).is_in([STATUS, ACTION]))
            .take()
    }
}
mod tasks {
    use crate::commands::{path, uid};
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement, TableRef};

    fn saved_followups(alias: &'static str) -> TableRef {
        TableRef::FunctionCall(
            Func::cust("pg_catalog.jsonb_each_text").arg(Expr::col((alias, "followups"))),
            "x".into(),
        )
    }
    pub(super) fn progress_staff() -> SelectStatement {
        let route = Query::select()
            .expr(Expr::val(1))
            .from(("private", "progress_context"))
            .and_where(
                Expr::col("route").is_in(["/rpc/course_closeout", "/rpc/confirm_course_closeout"]),
            )
            .take();
        let permissions = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "role_permissions"),
                "x",
                Expr::col(("x", "role")).equals(("r", "role")),
            )
            .and_where(Expr::col(("r", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("x", "permission")).eq("courses.manage"))
            .take();
        let staff = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "r")
            .and_where(Expr::col(("r", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("r", "role")).is_in([
                "admin",
                "owner",
                "management",
                "senior_lecturer",
                "lecturer",
            ]))
            .take();
        Query::select()
            .expr_as(Expr::col(("p", "id")), "id")
            .expr_as(Expr::col(("p", "display_name")), "name")
            .from_as(("public", "profiles"), "p")
            .and_where(Expr::col(("p", "active")).eq(true))
            .and_where(Expr::exists(route))
            .and_where(Expr::exists(permissions))
            .and_where(Expr::exists(staff))
            .take()
    }
    pub(super) fn progress_saved() -> SelectStatement {
        Query::select()
            .columns([
                ("r", "review_token"),
                ("r", "reviewed_at"),
                ("r", "reviewed_by"),
                ("r", "followups"),
            ])
            .from_as(("private", "course_closeout_reviews"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "progress_context"),
                "c",
                Expr::col(("c", "id")).equals(("r", "course_run_id")),
            )
            .and_where(
                Expr::col(("c", "route"))
                    .is_in(["/rpc/course_closeout", "/rpc/confirm_course_closeout"]),
            )
            .take()
    }
    pub(super) fn progress_visible_tasks() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("x", "key")), "kind")
            .expr_as(Expr::col(("t", "id")), "task_id")
            .columns([("t", "state")])
            .expr_as(Expr::col(("t", "display_name")), "name")
            .from_as(("private", "progress_saved"), "s")
            .cross_join(saved_followups("s"))
            .join_as(
                JoinType::InnerJoin,
                ("private", "work_visible"),
                "t",
                Expr::col(("t", "id")).eq(Expr::col(("x", "value")).cast_as("uuid")),
            )
            .take()
    }
    pub(super) fn progress_original_tasks() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("x", "key")), "kind")
            .expr_as(
                Expr::col(("t", "request_payload")).binary(PgBinOper::CastJsonField, "assignee_id"),
                "original",
            )
            .from_as(("private", "progress_saved"), "s")
            .cross_join(saved_followups("s"))
            .join_as(
                JoinType::LeftJoin,
                ("private", "work_tasks"),
                "t",
                Expr::col(("t", "id")).eq(Expr::col(("x", "value")).cast_as("uuid")),
            )
            .and_where(path().eq("/rpc/confirm_course_closeout"))
            .and_where(Expr::col(("s", "reviewed_by")).eq(uid()))
            .take()
    }
    pub(super) fn progress_own_tasks() -> SelectStatement {
        let context = Query::select()
            .expr(Expr::val(1))
            .from(("private", "progress_context"))
            .and_where(Expr::col("route").eq("/rpc/confirm_course_closeout"))
            .take();
        Query::select()
            .columns([("t", "id"), ("t", "assignee_id")])
            .from_as(("private", "work_tasks"), "t")
            .and_where(Expr::col(("t", "creator_id")).eq(uid()))
            .and_where(Expr::exists(context))
            .take()
    }
}
#[path = "progress/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("progress_scope", scope::progress_scope()),
    built_view!("progress_context", scope::progress_context()),
    built_view!("progress_members", scope::progress_members()),
    built_view!("progress_subject", scope::progress_subject()),
    built_view!("progress_sessions", details::progress_sessions()),
    built_view!("progress_marks", details::progress_marks()),
    built_view!("progress_scores", details::progress_scores()),
    built_view!("progress_policies", details::progress_policies()),
    built_view!("progress_assignments", details::progress_assignments()),
    built_view!("progress_framework", details::progress_framework()),
    built_view!("progress_certificates", details::progress_certificates()),
    built_view!("progress_decisions", details::progress_decisions()),
    built_view!("progress_levels", facts::progress_levels()),
    built_view!("progress_review_facts", facts::progress_review_facts()),
    built_view!("progress_quiz_attempts", facts::progress_quiz_attempts()),
    built_view!("progress_followups", facts::progress_followups()),
    built_view!(
        "progress_closeout_facts",
        closeout::progress_closeout_facts()
    ),
    built_view!("progress_staff", tasks::progress_staff()),
    built_view!("progress_saved", tasks::progress_saved()),
    built_view!("progress_visible_tasks", tasks::progress_visible_tasks()),
    built_view!("progress_original_tasks", tasks::progress_original_tasks()),
    built_view!("progress_own_tasks", tasks::progress_own_tasks()),
];

pub(super) fn commands(
    c: &mut crate::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    write::commands(c)
}
