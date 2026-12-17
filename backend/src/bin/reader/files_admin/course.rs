use sea_query::{
    Expr, ExprTrait, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
};

pub(super) fn filing_outline() -> SelectStatement {
    let active_sessions = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "course_sessions"), "s")
        .and_where(Expr::col(("s", "course_run_id")).equals(("r", "id")))
        .and_where(Expr::col(("s", "ends_at")).gt(sea_query::Func::cust("pg_catalog.now")))
        .take();
    let assignment = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id"))
                .equals(("j", "id"))
                .and(Expr::col(("c", "lecturer_id")).eq(Expr::col(("a", "id"))))
                .and(Expr::col(("c", "status")).eq("confirmed")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            Expr::col(("s", "claim_id"))
                .equals(("c", "id"))
                .and(Expr::col(("s", "released_at")).is_null()),
        )
        .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
        .and_where(Expr::col(("j", "status")).ne("archived"))
        .take();
    Query::select()
        .expr_as(Expr::col(("r", "id")), "run_id")
        .expr_as(Expr::col(("v", "id")), "version_id")
        .expr_as(Expr::col(("d", "id")), "document_id")
        .from_as(("private", "filing_actor"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id"))
                .equals(("a", "target"))
                .and(Expr::col(("r", "archived_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("a", "version_key"))
                .and(Expr::col(("v", "uploaded_by")).equals(("a", "id")))
                .and(Expr::col(("v", "status")).eq("clean"))
                .and(Expr::col(("v", "sha256")).binary(PgBinOper::Regex, "^[0-9a-f]{64}$")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "learning_file_documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "unfenced")).eq(true))
                .and(Expr::col(("d", "deleted_at")).is_null())
                .and(Expr::col(("d", "owner_id")).equals(("a", "id")))
                .and(Expr::col(("d", "uploaded_by")).equals(("a", "id")))
                .and(Expr::col(("d", "scope")).eq("personal"))
                .and(Expr::col(("d", "kind")).eq("material")),
        )
        .and_where(Expr::col(("a", "route")).eq("/rpc/save_course_teaching_outline"))
        .and_where(Expr::col(("a", "internal")).eq(true))
        .and_where(
            Expr::col(("a", "teacher"))
                .eq(true)
                .or(Expr::col(("a", "jobs"))
                    .eq(true)
                    .and(reader_role(&["admin"]))),
        )
        .and_where(Expr::exists(active_sessions))
        .and_where(Expr::exists(assignment))
        .take()
}
pub(super) fn filing_course() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "organisation_id"),
            ("a", "internal"),
            ("c", "installed_release"),
            ("c", "edition"),
            ("a", "session_key"),
            ("a", "version_key"),
        ])
        .from_as(("private", "filing_actor"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "learning_file_context"),
            "c",
            Expr::col(("c", "id")).equals(("a", "target")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_sessions"),
            "s",
            Expr::col(("s", "id"))
                .equals(("a", "session_key"))
                .and(Expr::col(("s", "course_run_id")).equals(("c", "id"))),
        )
        .and_where(Expr::col(("a", "route")).eq("/rpc/attach_course_session_evidence"))
        .and_where(Expr::col(("c", "premium")).eq(true))
        .and_where(Expr::col(("c", "writable")).eq(true))
        .and_where(
            Expr::col(("c", "manager"))
                .or(Expr::col(("c", "teacher")))
                .or(Expr::col(("c", "client")).and(
                    Expr::col(("a", "internal")).or(reader_role(&[
                        "management",
                        "lecturer",
                        "senior_lecturer",
                    ])
                    .not()),
                )),
        )
        .take()
}

fn reader_role(roles: &[&'static str]) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").is_in(roles.iter().copied()))
            .take(),
    )
}
