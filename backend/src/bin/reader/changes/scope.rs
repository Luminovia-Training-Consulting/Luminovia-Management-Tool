use crate::{commands::distinct, reader_scope::grant};
use sea_query::extension::postgres::PgBinOper;
use sea_query::{
    Asterisk, Expr, ExprTrait, Func,
    JoinType::{CrossJoin, InnerJoin, LeftJoin},
    Query, SelectStatement,
};

fn col(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}

fn role(roles: &[&'static str]) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").is_in(roles.iter().copied()))
            .take(),
    )
}

pub(super) fn change_actor() -> SelectStatement {
    Query::select()
        .column(("a", Asterisk))
        .expr_as(grant("finance.manage"), "finance")
        .expr_as(grant("finance.gross.read"), "gross")
        .expr_as(role(&["admin", "management"]), "correction")
        .expr_as(role(&["owner"]), "owner")
        .from_as(("private", "market_actor"), "a")
        .take()
}

pub(super) fn change_claims() -> SelectStatement {
    let staff = col("a", "manager")
        .or(col("a", "teacher").and(col("c", "lecturer_id").equals(("a", "id"))));
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "job_id"),
            ("c", "lecturer_id"),
            ("c", "status"),
            ("c", "created_at"),
            ("j", "course_run_id"),
        ])
        .expr_as(staff.clone(), "staff")
        .expr_as(col("m", "organisation_id"), "customer_id")
        .expr_as(col("l", "claim_id").is_not_null(), "commissioned")
        .from_as(("public", "job_claims"), "c")
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            col("j", "id").equals(("c", "job_id")),
        )
        .join_as(CrossJoin, ("private", "change_actor"), "a", Expr::val(true))
        .join_as(
            LeftJoin,
            ("public", "course_runs"),
            "r",
            col("r", "id").equals(("j", "course_run_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "claim_revenue_ledger"),
            "l",
            col("l", "claim_id").equals(("c", "id")),
        )
        .join_as(
            LeftJoin,
            ("private", "dashboard_memberships"),
            "m",
            col("m", "organisation_id").eq(Func::coalesce([
                col("l", "organisation_id"),
                col("r", "organisation_id"),
            ])),
        )
        .and_where(staff.or(col("m", "organisation_id").is_not_null()))
        .take()
}

pub(super) fn change_visible() -> SelectStatement {
    let requester = col("r", "requester_id").equals(("a", "id"));
    let company_review = col("r", "company_review_patch").is_not_null();
    let review_visible = company_review.clone().and(
        col("a", "manager")
            .and(col("a", "owner").or(col("a", "correction")))
            .or(requester
                .clone()
                .and(col("r", "company_review_organisation_id").equals(("c", "customer_id")))),
    );
    let regular_visible = col("r", "company_review_patch").is_null().and(
        requester.clone().or(col("c", "staff").and(
            col("r", "requires_coordination")
                .not()
                .or(col("r", "shared_schedule_group_id").is_not_null())
                .or(col("r", "status").ne("draft").and(col("a", "manager"))),
        )),
    );
    let original = |key| col("r", "original").binary(PgBinOper::CastJsonField, key);
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "claim_id"),
            ("r", "status"),
            ("r", "created_at"),
            ("r", "reason"),
            ("r", "requires_coordination"),
        ])
        .expr_as(col("r", "shared_schedule_group_id"), "group_id")
        .expr_as(company_review, "review")
        .expr_as(original("job_id"), "job_id")
        .expr_as(original("title"), "title")
        .expr_as(original("time_zone"), "time_zone")
        .expr_as(original("course_run_id"), "run_id")
        .expr_as(
            col("r", "proposed").binary(PgBinOper::CastJsonField, "cancel"),
            "cancel",
        )
        .expr_as(col("c", "job_id"), "current_job")
        .column(("c", "staff"))
        .expr_as(col("p", "display_name"), "lecturer_name")
        .from_as(("private", "assignment_change_requests"), "r")
        .join_as(
            InnerJoin,
            ("private", "change_claims"),
            "c",
            col("c", "id").equals(("r", "claim_id")),
        )
        .join_as(CrossJoin, ("private", "change_actor"), "a", Expr::val(true))
        .join_as(
            LeftJoin,
            ("public", "profiles"),
            "p",
            col("p", "id")
                .equals(("r", "lecturer_id"))
                .and(col("c", "staff")),
        )
        .and_where(requester.or(col("c", "staff")))
        .and_where(review_visible.or(regular_visible))
        .take()
}

pub(super) fn change_group() -> SelectStatement {
    let is_changed = |field| {
        distinct(
            col("r", "original").binary(PgBinOper::GetJsonField, field),
            col("r", "proposed").binary(PgBinOper::GetJsonField, field),
        )
    };
    let commissioned = Query::select()
        .expr(1)
        .from_as(("private", "claim_revenue_ledger"), "l")
        .and_where(col("l", "claim_id").equals(("r", "claim_id")))
        .take();
    let visible_group = Query::select()
        .expr(1)
        .from_as(("private", "change_visible"), "v")
        .and_where(col("v", "group_id").equals(("r", "shared_schedule_group_id")))
        .take();
    Query::select()
        .expr_as(col("r", "shared_schedule_group_id"), "group_id")
        .columns([
            ("r", "status"),
            ("r", "id"),
            ("r", "shared_schedule_offer_hash"),
        ])
        .expr_as(
            col("r", "original").binary(PgBinOper::CastJsonField, "course_run_id"),
            "run_id",
        )
        .expr_as(
            is_changed("amount")
                .or(is_changed("total_amount"))
                .or(is_changed("rate_unit")),
            "repriced",
        )
        .expr_as(Expr::exists(commissioned), "commissioned")
        .from_as(("private", "assignment_change_requests"), "r")
        .and_where(Expr::exists(visible_group))
        .take()
}

#[test]
fn visibility_keeps_company_patch_and_shared_group_fences() {
    let visible = change_visible().to_string(sea_query::PostgresQueryBuilder);
    assert!(visible.contains(r#""r"."company_review_organisation_id" = "c"."customer_id""#));
    assert!(visible.contains(r#""r"."shared_schedule_group_id" IS NOT NULL"#));
    let group = change_group().to_string(sea_query::PostgresQueryBuilder);
    assert_eq!(group.matches("IS DISTINCT FROM").count(), 3);
    assert!(group.contains(r#""v"."group_id" = "r"."shared_schedule_group_id""#));
}
