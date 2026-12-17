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
        .and_where(Expr::col(("r", "manager")).or(Expr::col(("p", "id")).equals(("r", "actor"))))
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
