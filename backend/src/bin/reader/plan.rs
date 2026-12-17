use super::{
    Projection,
    commands::{Commands, uid},
    reader_scope::grant,
};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

const PLAN_ROLES: [&str; 3] = ["owner", "admin", "management"];

pub(super) fn authorized_role() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").is_in(PLAN_ROLES))
            .take(),
    )
}

pub(super) const PROJECTIONS: &[Projection] =
    &[built_view!("plan_price_authority", price_authority())];

fn price_authority() -> SelectStatement {
    let gross = grant("finance.gross.read");
    let priced = Expr::col(("o", "platform_percent_override"))
        .is_not_null()
        .or(Expr::col(("o", "platform_share_per_teaching_day")).is_not_null());
    let visible = Expr::col(("a", "actor"))
        .equals(("j", "created_by"))
        .or(gross.clone());
    Query::select()
        .columns([("j", "id"), ("j", "created_by"), ("j", "company_internal")])
        .expr_as(priced, "priced")
        .expr_as(gross, "gross")
        .expr_as(grant("courses.pricing.manage"), "pricing")
        .from_as(("private", "plan_cat_actor"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("a", "jobs")).and(visible),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "job_commission_offers"),
            "o",
            Expr::col(("o", "job_id")).equals(("j", "id")),
        )
        .take()
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install_built(
        "plan_batch_",
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "plan_cat_actor"))
                .take(),
        ),
        &[
            (
                "account",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "roles",
                "role",
                "public.user_roles",
                Expr::col("user_id").eq(uid()).and(Expr::col("role").is_in([
                    "admin",
                    "owner",
                    "management",
                ])),
                "select,update(role)",
            ),
            (
                "platform",
                "enabled",
                "private.platform_lms_settings",
                Expr::col("singleton"),
                "select,update(enabled)",
            ),
            (
                "receipts",
                "actor_id,request_id,request_digest,operation_receipts",
                "private.platform_json_plan_receipts",
                Expr::col("actor_id").eq(uid()),
                "select,insert",
            ),
        ],
    )
}

#[test]
fn explicit_zero_price_is_present_and_pricing_permission_is_independent() {
    use sea_query::PostgresQueryBuilder;
    let sql = price_authority().to_string(PostgresQueryBuilder);
    assert!(sql.contains(r#""o"."platform_percent_override" IS NOT NULL OR "o"."platform_share_per_teaching_day" IS NOT NULL"#));
    assert!(sql.contains("'courses.pricing.manage'"));
    assert!(sql.contains("'finance.gross.read'"));
    assert!(sql.contains(r#""a"."actor" = "j"."created_by""#));
}
