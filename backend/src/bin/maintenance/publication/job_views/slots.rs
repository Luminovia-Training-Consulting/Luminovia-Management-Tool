use sea_query::{
    Expr, ExprTrait,
    JoinType::{CrossJoin, InnerJoin, LeftJoin},
    Query, SelectStatement,
    extension::postgres::PgBinOper,
};

pub(super) fn slots() -> SelectStatement {
    Query::select()
        .columns([("s", "id"), ("s", "starts_at"), ("s", "ends_at")])
        .expr_as(
            Expr::col(("d", "defaults")).binary(PgBinOper::CastJsonField, "mode"),
            "mode",
        )
        .column(("d", "overrides_enabled"))
        .expr_as(
            Expr::col(("o", "config")).binary(PgBinOper::CastJsonField, "mode"),
            "override_mode",
        )
        .from_as(("public", "job_sessions"), "s")
        .join_as(
            InnerJoin,
            ("portal_publication", "job"),
            "j",
            Expr::col(("j", "id")).equals(("s", "job_id")),
        )
        .join_as(
            LeftJoin,
            ("public", "course_sessions"),
            "c",
            Expr::col(("c", "id"))
                .equals(("s", "course_session_id"))
                .and(Expr::col(("c", "course_run_id")).equals(("j", "course_run_id"))),
        )
        .join_as(
            LeftJoin,
            ("private", "training_course_delivery"),
            "d",
            Expr::col(("d", "course_run_id")).equals(("c", "course_run_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "training_session_delivery"),
            "o",
            Expr::col(("o", "course_session_id")).equals(("c", "id")),
        )
        .take()
}

pub(super) fn claims() -> SelectStatement {
    Query::select()
        .column(("c", "status"))
        .from_as(("public", "job_claims"), "c")
        .join_as(
            InnerJoin,
            ("portal_publication", "job"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .take()
}

pub(super) fn topics() -> SelectStatement {
    let required = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "job_requirements"), "r")
            .and_where(Expr::col(("r", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("r", "topic_id")).equals(("t", "id")))
            .take(),
    );
    Query::select()
        .columns([("t", "id"), ("t", "parent_id")])
        .expr_as(Expr::col(("t", "archived_at")).is_null(), "active")
        .expr_as(required, "required")
        .from_as(("public", "topics"), "t")
        .join_as(
            CrossJoin,
            ("portal_publication", "job"),
            "j",
            Expr::val(true),
        )
        .take()
}

#[test]
fn slot_metadata_checks_both_session_and_course() {
    let sql = slots().to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.contains(r#""c"."id" = "s"."course_session_id""#));
    assert!(sql.contains(r#""c"."course_run_id" = "j"."course_run_id""#));
    assert!(sql.contains(r#"AS "override_mode""#));
}
