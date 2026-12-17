use sea_query::{
    CommonTableExpression, Expr, ExprTrait,
    JoinType::{CrossJoin, InnerJoin},
    Order, Query, SelectStatement, UnionType, WithClause,
};

fn edge(field: &'static str, order: Order) -> Expr {
    Expr::from(
        Query::select()
            .column(field)
            .from("slots")
            .order_by(field, order)
            .limit(1)
            .take(),
    )
}

fn busy(table: &'static str, owner: &'static str, filter: Expr) -> SelectStatement {
    Query::select()
        .expr(Expr::val(false))
        .columns([("x", "starts_at"), ("x", "ends_at")])
        .from_as(("private", "academy_staff_target"), "t")
        .join_as(
            InnerJoin,
            ("public", table),
            "x",
            Expr::col(("x", owner)).equals(("t", "instructor_id")),
        )
        .join_as(CrossJoin, "bounds", "b", Expr::val(true))
        .and_where(filter)
        .and_where(Expr::col(("x", "starts_at")).lt(Expr::col(("b", "hi"))))
        .and_where(Expr::col(("x", "ends_at")).gt(Expr::col(("b", "lo"))))
        .take()
}

pub(super) fn academy_staff_boundaries() -> SelectStatement {
    let slots = Query::select()
        .columns(["starts_at", "ends_at"])
        .from(("private", "academy_staff_slots"))
        .take();
    let bounds = Query::select()
        .expr_as(edge("starts_at", Order::Asc), "lo")
        .expr_as(edge("ends_at", Order::Desc), "hi")
        .take();
    let windows = Query::select()
        .expr_as(Expr::val(true), "course_slot")
        .columns(["starts_at", "ends_at"])
        .from("slots")
        .unions([
            (
                UnionType::All,
                busy(
                    "assignment_sessions",
                    "lecturer_id",
                    Expr::col(("x", "released_at")).is_null(),
                ),
            ),
            (
                UnionType::All,
                busy("personal_events", "user_id", Expr::val(true)),
            ),
            (
                UnionType::All,
                busy(
                    "lecturer_availability",
                    "user_id",
                    Expr::col(("x", "kind")).eq("unavailable"),
                ),
            ),
        ])
        .take();
    let with = WithClause::new()
        .cte(
            CommonTableExpression::new()
                .table_name("slots")
                .materialized(true)
                .query(slots)
                .to_owned(),
        )
        .cte(
            CommonTableExpression::new()
                .table_name("bounds")
                .query(bounds)
                .to_owned(),
        )
        .cte(
            CommonTableExpression::new()
                .table_name("windows")
                .query(windows)
                .to_owned(),
        )
        .to_owned();
    let close = Query::select()
        .expr(Expr::val(false))
        .column(("w", "ends_at"))
        .take();
    let endpoints = Query::select()
        .expr_as(Expr::val(true), "opening")
        .expr_as(Expr::col(("w", "starts_at")), "boundary_at")
        .union(UnionType::All, close)
        .take();
    Query::select()
        .columns([("w", "course_slot"), ("e", "opening"), ("e", "boundary_at")])
        .from_as("windows", "w")
        .join_lateral(InnerJoin, endpoints, "e", Expr::val(true))
        .and_where(Expr::col(("w", "starts_at")).ne(Expr::col(("w", "ends_at"))))
        // Replaced by the installer with the approved staffing query predicate.
        .and_where(Expr::custom_keyword("__BOUNDARY_PREDICATE__"))
        .with_cte(with)
        .take()
}

#[test]
fn staff_boundaries_keep_one_slots_snapshot_and_unquoted_predicate_pin() {
    let sql = academy_staff_boundaries().to_string(sea_query::PostgresQueryBuilder);
    let sql = sql.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(sql.contains(r#""slots" AS MATERIALIZED"#));
    assert_eq!(sql.matches("academy_staff_slots").count(), 1);
    assert!(sql.contains("AND __BOUNDARY_PREDICATE__"));
}
