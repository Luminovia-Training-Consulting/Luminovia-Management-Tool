//! Single-course facts for the privileged JSON editor. The plan actor is
//! checked again here because a plan can change its own account roles.
use super::{Projection, commands::Commands};
mod facts {
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    pub(super) fn plan_tool_editors() -> SelectStatement {
        Query::select()
            .column(("a", "id"))
            .from_as(("private", "plan_tool_scope"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "assessment_course"),
                "a",
                Expr::col(("a", "id"))
                    .equals(("r", "id"))
                    .and(Expr::col(("a", "staff")).and(Expr::col(("a", "writable")))),
            )
            .take()
    }
    pub(super) fn plan_tool_exam() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("s", "version")), "settings_version")
            .column(("s", "required"))
            .expr_as(Expr::col(("e", "version")), "schedule_version")
            .columns([
                ("e", "title"),
                ("e", "visible_from"),
                ("e", "starts_at"),
                ("e", "ends_at"),
                ("e", "pass_percent"),
            ])
            .expr_as(Expr::col(("e", "published_at")).is_not_null(), "published")
            .expr_as(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "course_exam_results"), "x")
                        .and_where(Expr::col(("x", "run_id")).equals(("r", "id")))
                        .take(),
                ),
                "results",
            )
            .expr_as(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "course_submissions"), "x")
                        .and_where(Expr::col(("x", "run_id")).equals(("r", "id")))
                        .and_where(Expr::col(("x", "is_exam")))
                        .and_where(Expr::col(("x", "withdrawn_at")).is_null())
                        .take(),
                ),
                "submitted",
            )
            .from_as(("private", "plan_tool_editors"), "r")
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_exam_settings"),
                "s",
                Expr::col(("s", "run_id")).equals(("r", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_timed_exams"),
                "e",
                Expr::col(("e", "run_id")).equals(("r", "id")),
            )
            .take()
    }
    pub(super) fn plan_tool_quiz() -> SelectStatement {
        let version = Func::coalesce([Expr::col(("q", "version")), Expr::val(0)]);
        let has_version = |table: &'static str| {
            Expr::exists(
                Query::select()
                    .expr(1)
                    .from_as(("private", table), "s")
                    .and_where(Expr::col(("s", "run_id")).equals(("r", "id")))
                    .and_where(Expr::col(("s", "quiz_version")).eq(version.clone()))
                    .take(),
            )
        };
        Query::select()
            .columns([
                ("q", "version"),
                ("q", "questions"),
                ("q", "pass_percent"),
                ("q", "max_attempts"),
                ("q", "published"),
            ])
            .expr_as(has_version("course_quiz_bank_sources"), "sourced")
            .expr_as(has_version("course_quiz_pool_blueprints"), "pooled")
            .from_as(("private", "plan_tool_editors"), "r")
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_quizzes"),
                "h",
                Expr::col(("h", "run_id")).equals(("r", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_quiz_versions"),
                "q",
                Expr::col(("q", "run_id"))
                    .equals(("r", "id"))
                    .and(Expr::col(("q", "version")).equals(("h", "version"))),
            )
            .take()
    }
    pub(super) fn plan_tool_shares() -> SelectStatement {
        Query::select()
            .column(("f", "id"))
            .from_as(("private", "learning_file_resources"), "f")
            .join_as(
                JoinType::InnerJoin,
                ("private", "plan_tool_editors"),
                "r",
                Expr::col(("r", "id")).equals(("f", "run_id")),
            )
            .take()
    }
}
mod scope {
    use crate::commands::{path, setting};
    use crate::plan::authorized_role;
    use crate::reader_scope::lecturer;
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn plan_tool_scope() -> SelectStatement {
        let outline = Query::select()
            .column("revision")
            .from_as(("private", "course_teaching_outlines"), "o")
            .and_where(Expr::col(("o", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("o", "lecturer_id")).equals(("a", "id")))
            .take();
        Query::select()
            .columns([("r", "id"), ("r", "organisation_id")])
            .expr_as(Expr::col(("a", "id")), "actor")
            .expr_as(Expr::col(("a", "manager")), "manager")
            .expr_as(
                Expr::SubQuery(None, Box::new(outline.into())),
                "outline_revision",
            )
            .from_as(("public", "course_runs"), "r")
            .join_as(
                JoinType::CrossJoin,
                ("private", "start_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(Expr::col(("a", "internal")))
            .and_where(Expr::col(("r", "archived_at")).is_null())
            .and_where(authorized_role())
            .and_where(path().eq("/rpc/platform_json_plan"))
            .and_where(
                Expr::col(("r", "id"))
                    .cast_as("text")
                    .eq(setting("luminovia.plan_tool_run")),
            )
            .take()
    }

    pub(super) fn plan_tool_sessions() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("s", "ends_at")).cast_as("text"), "ends_at")
            .from_as(("public", "course_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "plan_tool_scope"),
                "r",
                Expr::col(("r", "id")).equals(("s", "course_run_id")),
            )
            .take()
    }

    pub(super) fn plan_tool_staff() -> SelectStatement {
        let admin = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("u", "role")).eq("admin"))
                .take(),
        );
        let jobs_permission = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "user_roles"), "u")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "role_permissions"),
                    "x",
                    Expr::col(("x", "role")).equals(("u", "role")),
                )
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("x", "permission")).eq("jobs.manage"))
                .take(),
        );
        let assignment = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "assignment_sessions"), "s")
                .and_where(Expr::col(("s", "claim_id")).equals(("c", "id")))
                .and_where(Expr::col(("s", "released_at")).is_null())
                .take(),
        );
        let file = Query::select()
            .columns([("v", "id"), ("v", "original_name"), ("v", "uploaded_by")])
            .from_as(("public", "document_versions"), "v")
            .join_as(
                JoinType::InnerJoin,
                ("private", "learning_file_documents"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("v", "document_id"))
                    .and(Expr::col(("d", "owner_id")).equals(("v", "uploaded_by")))
                    .and(Expr::col(("d", "uploaded_by")).equals(("v", "uploaded_by"))),
            )
            .and_where(Expr::col(("d", "unfenced")))
            .and_where(Expr::col(("d", "deleted_at")).is_null())
            .and_where(Expr::col(("d", "scope")).eq("personal"))
            .and_where(Expr::col(("d", "kind")).eq("material"))
            .and_where(Expr::col(("v", "status")).eq("clean"))
            .and_where(Expr::col(("v", "sha256")).binary(PgBinOper::Regex, "^[0-9a-f]{64}$"))
            .take();
        Query::select()
            .distinct()
            .columns([("p", "id"), ("p", "display_name")])
            .expr_as(Expr::col(("p", "id")).equals(("r", "actor")), "own")
            .column(("o", "revision"))
            .expr_as(Expr::col(("f", "id")), "file_id")
            .column(("f", "original_name"))
            .from_as(("private", "plan_tool_scope"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "course_run_id"))
                    .equals(("r", "id"))
                    .and(Expr::col(("j", "status")).ne("archived")),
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
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_teaching_outlines"),
                "o",
                Expr::col(("o", "course_run_id"))
                    .equals(("r", "id"))
                    .and(Expr::col(("o", "lecturer_id")).equals(("p", "id"))),
            )
            .join_subquery(
                JoinType::LeftJoin,
                file,
                "f",
                Expr::col(("f", "id"))
                    .equals(("o", "version_id"))
                    .and(Expr::col(("f", "uploaded_by")).equals(("p", "id"))),
            )
            .and_where(
                Expr::col(("r", "manager")).or(Expr::col(("p", "id")).equals(("r", "actor"))),
            )
            .and_where(assignment)
            .and_where(lecturer(("p", "id")).or(admin.and(jobs_permission)))
            .take()
    }

    pub(super) fn plan_tool_readiness() -> SelectStatement {
        Query::select()
            .columns([
                ("s", "version"),
                ("s", "materials_required"),
                ("s", "customer_required"),
                ("s", "contact_required"),
                ("s", "agreement_required"),
                ("s", "instructions_required"),
                ("s", "preparation_deadline"),
                ("s", "meeting_url"),
                ("s", "instructions"),
            ])
            .from_as(("private", "plan_tool_scope"), "r")
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_readiness_settings"),
                "s",
                Expr::col(("s", "course_run_id")).equals(("r", "id")),
            )
            .and_where(Expr::col(("r", "manager")))
            .take()
    }
}
mod write {
    use crate::commands::{Commands, member, setting, uid};
    use sea_query::{Expr, ExprTrait, Query};

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let scope = Query::select()
            .expr(1)
            .from(("private", "plan_tool_scope"))
            .take();
        c.install_built(
            "plan_tool_lock_",
            Expr::exists(scope),
            &[
                (
                    "profile",
                    "id",
                    "public.profiles",
                    Expr::col("id").eq(uid()).and(Expr::col("active")),
                    "select,update(id)",
                ),
                (
                    "run",
                    "id",
                    "public.course_runs",
                    Expr::col("id")
                        .cast_as("text")
                        .eq(setting("luminovia.plan_tool_run"))
                        .and(Expr::col("archived_at").is_null()),
                    "select,update(id)",
                ),
                (
                    "platform",
                    "singleton",
                    "private.platform_lms_settings",
                    Expr::col("singleton")
                        .eq(true)
                        .and(Expr::col("enabled").eq(true)),
                    "select,update(singleton)",
                ),
                (
                    "company",
                    "id",
                    "public.organisations",
                    member("id", "plan_tool_scope", "organisation_id")
                        .and(Expr::col("archived_at").is_null()),
                    "select,update(id)",
                ),
                (
                    "premium",
                    "organisation_id",
                    "private.company_premium_settings",
                    member("organisation_id", "plan_tool_scope", "organisation_id")
                        .and(Expr::col("enabled").eq(true))
                        .and(Expr::col("activation").eq(true)),
                    "select,update(organisation_id)",
                ),
                (
                    "roles",
                    "role,user_id",
                    "public.user_roles",
                    Expr::col("user_id").eq(uid()),
                    "select,update(user_id)",
                ),
                (
                    "claims",
                    "id",
                    "public.job_claims",
                    Expr::col("lecturer_id")
                        .eq(uid())
                        .and(Expr::col("status").eq("confirmed"))
                        .and(
                            Expr::col("job_id").in_subquery(
                                Query::select()
                                    .column(("j", "id"))
                                    .from_as(("public", "jobs"), "j")
                                    .join_as(
                                        sea_query::JoinType::InnerJoin,
                                        ("private", "plan_tool_scope"),
                                        "r",
                                        Expr::col(("r", "id")).equals(("j", "course_run_id")),
                                    )
                                    .take(),
                            ),
                        ),
                    "select,update(id)",
                ),
            ],
        )
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("plan_tool_scope", scope::plan_tool_scope()),
    built_view!("plan_tool_sessions", scope::plan_tool_sessions()),
    built_view!("plan_tool_staff", scope::plan_tool_staff()),
    built_view!("plan_tool_readiness", scope::plan_tool_readiness()),
    built_view!("plan_tool_editors", facts::plan_tool_editors()),
    built_view!("plan_tool_exam", facts::plan_tool_exam()),
    built_view!("plan_tool_quiz", facts::plan_tool_quiz()),
    built_view!("plan_tool_shares", facts::plan_tool_shares()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}

#[test]
fn course_tools_keep_outline_file_ownership_and_staff_visibility() {
    use sea_query::PostgresQueryBuilder;
    let staff = scope::plan_tool_staff().to_string(PostgresQueryBuilder);
    assert!(staff.starts_with("SELECT DISTINCT"));
    assert!(staff.contains(r#""d"."owner_id" = "v"."uploaded_by""#));
    assert!(staff.contains(r#""s"."released_at" IS NULL"#));
    assert!(staff.contains(r#""f"."id" AS "file_id""#));
    assert!(staff.contains(r#""v"."sha256" ~ '^[0-9a-f]{64}$'"#));
    // Permission may be granted by a role other than the admin role.
    assert!(staff.contains(r#""u"."role" = 'admin'"#));
    assert!(staff.contains(r#""x"."permission" = 'jobs.manage'"#));
    assert_eq!(staff.matches(r#""public"."user_roles""#).count(), 3);
}
