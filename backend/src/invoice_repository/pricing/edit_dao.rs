use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, JoinType, Query};
use sqlx::{PgConnection, postgres::PgRow};
pub(super) async fn editable(db: &mut PgConnection, id: &str) -> sqlx::Result<PgRow> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("e", "organisation_id")).cast_as("text"))
            .columns([
                ("e", "currency"),
                ("e", "version"),
                ("e", "gross"),
                ("e", "edition"),
                ("p", "company_internal"),
                ("p", "rate_unit"),
                ("p", "time_zone"),
            ])
            .expr_as(Expr::col(("p", "currency")), "offer_currency")
            .columns([("p", "pricing_mode"), ("p", "policy_version")])
            .exprs(
                [
                    "gross_amount",
                    "gross_total_amount",
                    "platform_share_per_teaching_day",
                    "platform_share_fixed_total",
                    "platform_percent_override",
                    "platform_total_amount",
                    "regular_percent",
                    "senior_percent",
                ]
                .map(|field| Expr::col(("p", field)).cast_as("text")),
            )
            .expr_as(
                Expr::col(("d", "regular_percent")).cast_as("text"),
                "default_regular",
            )
            .expr_as(
                Expr::col(("d", "senior_percent")).cast_as("text"),
                "default_senior",
            )
            .from_as(("private", "pricing_editable"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("private", "pricing_visible_policy"),
                "p",
                Expr::col(("p", "id")).equals(("e", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "pricing_policy"),
                "d",
                Expr::Constant(true.into()),
            )
            .and_where(Expr::col(("e", "id")).eq(uuid(id))),
    );
    sqlx::query_with(sql, args).fetch_one(db).await
}
