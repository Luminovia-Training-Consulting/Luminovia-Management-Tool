use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

pub(super) fn start_delivery() -> SelectStatement {
    let indexed = Query::select()
        .column("id")
        .from(("private", "start_run_index_v2"))
        .take();
    let allocation = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "start_allocations"), "x")
        .and_where(Expr::col(("x", "run_id")).equals(("r", "id")))
        .and_where(Expr::col(("x", "lecturer_id")).eq(Func::cust("auth.uid")))
        .take();
    Query::select()
        .expr_as(Expr::col(("r", "id")), "run_id")
        .columns([
            ("r", "time_zone"),
            ("r", "delivery_type"),
            ("r", "venue"),
            ("s", "meeting_url"),
            ("l", "url"),
            ("l", "company_platform"),
            ("d", "defaults"),
            ("d", "overrides_enabled"),
        ])
        .from_as(("public", "course_runs"), "r")
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_readiness_settings"),
            "s",
            Expr::col(("s", "course_run_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_meeting_links"),
            "l",
            Expr::col(("l", "course_run_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "training_course_delivery"),
            "d",
            Expr::col(("d", "course_run_id")).equals(("r", "id")),
        )
        .and_where(Expr::col(("r", "archived_at")).is_null())
        .and_where(
            Expr::col(("r", "id")).in_subquery(indexed).or(Expr::from(
                Func::cust("pg_catalog.current_setting")
                    .arg("request.path")
                    .arg(true),
            )
            .eq("/rpc/set_course_access_prepared")
            .and(Expr::exists(allocation))),
        )
        .take()
}
