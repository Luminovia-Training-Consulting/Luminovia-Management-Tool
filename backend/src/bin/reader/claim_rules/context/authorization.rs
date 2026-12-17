//! Authorized claim context inputs for allocation, import, and platform planning.
use sea_query::{Expr, ExprTrait, Query, SelectStatement};

pub(super) fn authorization() -> SelectStatement {
    let allocation = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "allocation_scope"), "s")
        .and_where(Expr::col(("s", "offer")).equals(("i", "job")))
        .and_where(Expr::col(("s", "teacher")).equals(("i", "person")))
        .take();
    let imported = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "import_jobs"), "j")
            .and_where(Expr::col(("j", "id")).equals(("i", "job")))
            .take(),
    )
    .and(Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "exchange_teachers"), "p")
            .and_where(Expr::col(("p", "id")).equals(("i", "person")))
            .take(),
    ));
    let planned = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "plan_cat_actor"), "x")
            .and_where(Expr::col(("x", "management")))
            .and_where(Expr::col(("x", "jobs")))
            .and_where(Expr::col(("x", "courses")))
            .and_where(Expr::col(("x", "job")).equals(("i", "job")))
            .take(),
    )
    .and(Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "plan_cat_records"), "j")
            .and_where(Expr::col(("j", "id")).equals(("i", "job")))
            .take(),
    ))
    .and(Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "plan_cat_quote"), "p")
            .and_where(Expr::col(("p", "id")).equals(("i", "person")))
            .take(),
    ));
    Query::select()
        .columns([
            ("i", "job"),
            ("i", "person"),
            ("i", "request_id"),
            ("i", "route"),
        ])
        .from_as("input", "i")
        .and_where(Expr::col(("i", "request_id")).is_not_null())
        .and_where(
            Expr::exists(allocation)
                .or(Expr::col(("i", "route"))
                    .is_in([
                        "/rpc/import_course_json",
                        "/rpc/import_course_json_batch_item",
                    ])
                    .and(imported))
                .or(Expr::col(("i", "route"))
                    .eq("/rpc/platform_json_plan")
                    .and(planned)),
        )
        .take()
}
