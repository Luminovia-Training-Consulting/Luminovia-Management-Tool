use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

pub(super) fn reader_job_links() -> SelectStatement {
    let mut request = Query::select()
        .columns(["job_id", "organisation_id"])
        .from(("private", "client_course_requests"))
        .and_where(Expr::col("job_id").is_not_null())
        .and_where(Expr::col("organisation_id").is_not_null())
        .take();
    let offer = Query::select()
        .columns(["job_id", "organisation_id"])
        .from(("private", "job_commission_offers"))
        .and_where(Expr::col("organisation_id").is_not_null())
        .take();
    let courses = Query::select()
        .expr(Expr::col(("j", "id")))
        .expr(Expr::col(("r", "organisation_id")))
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .and_where(Expr::col(("r", "organisation_id")).is_not_null())
        .take();
    request
        .union(UnionType::Distinct, offer)
        .union(UnionType::Distinct, courses)
        .take()
}
pub(super) fn reader_job_owners() -> SelectStatement {
    let other = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "reader_job_links"), "other")
        .and_where(Expr::col(("other", "job_id")).equals(("l", "job_id")))
        .and_where(Expr::col(("other", "organisation_id")).ne(Expr::col(("l", "organisation_id"))))
        .take();
    Query::select()
        .columns([("l", "job_id"), ("l", "organisation_id")])
        .from_as(("private", "reader_job_links"), "l")
        .and_where(Expr::exists(other).not())
        .take()
}
