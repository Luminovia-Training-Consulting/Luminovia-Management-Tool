use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement, UnionType,
};

fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}

fn lecturer_route() -> Expr {
    c("p", "lecturer")
        .and(c("p", "path").is_in(["/rpc/person_profile", "/rpc/own_profile_details"]))
}

pub(super) fn profiles_delivery() -> SelectStatement {
    let now = || Func::cust("pg_catalog.now");
    let existing = Query::select()
        .expr(1)
        .from_as(("private", "delivery_records"), "r")
        .and_where(c("r", "session_id").equals(("t", "session_id")))
        .take();
    let timesheets = Query::select()
        .columns([("t", "starts_at"), ("t", "ends_at"), ("t", "break_minutes")])
        .from_as(("private", "teaching_timesheets"), "t")
        .join_as(
            InnerJoin,
            ("private", "profiles_target"),
            "p",
            c("p", "id").equals(("t", "lecturer_id")),
        )
        .and_where(lecturer_route())
        .and_where(c("t", "state").eq("approved"))
        .and_where(c("t", "ends_at").lte(now()))
        .and_where(Expr::exists(existing).not())
        .take();
    Query::select()
        .expr_as(c("s", "actual_start"), "starts_at")
        .expr_as(c("s", "actual_end"), "ends_at")
        .column(("t", "break_minutes"))
        .from_as(("private", "profiles_target"), "p")
        .join_as(
            InnerJoin,
            ("public", "assignment_sessions"),
            "a",
            c("p", "id").equals(("a", "lecturer_id")),
        )
        .join_as(
            InnerJoin,
            ("private", "delivery_records"),
            "r",
            c("r", "session_id")
                .equals(("a", "id"))
                .and(c("r", "status").eq("confirmed")),
        )
        .join_as(
            InnerJoin,
            ("private", "delivery_submissions"),
            "s",
            c("s", "id")
                .equals(("r", "latest_submission_id"))
                .and(c("s", "session_id").equals(("a", "id")))
                .and(c("s", "lecturer_id").equals(("a", "lecturer_id"))),
        )
        .join_as(
            LeftJoin,
            ("private", "teaching_timesheets"),
            "t",
            c("t", "session_id")
                .equals(("a", "id"))
                .and(c("t", "lecturer_id").equals(("a", "lecturer_id")))
                .and(c("t", "state").eq("approved"))
                .and(c("t", "starts_at").equals(("s", "actual_start")))
                .and(c("t", "ends_at").equals(("s", "actual_end"))),
        )
        .and_where(lecturer_route())
        .and_where(c("s", "actual_end").lte(now()))
        .union(UnionType::All, timesheets)
        .take()
}

#[test]
fn delivery_preserves_the_timesheet_fallback_and_exact_submission() {
    let sql = profiles_delivery().to_string(sea_query::PostgresQueryBuilder);
    assert_eq!(sql.matches("UNION ALL").count(), 1);
    assert_eq!(sql.matches("pg_catalog.now()").count(), 2);
    assert!(sql.contains(r#""s"."id" = "r"."latest_submission_id""#));
    assert!(sql.contains(r#""r"."session_id" = "t"."session_id""#));
}
