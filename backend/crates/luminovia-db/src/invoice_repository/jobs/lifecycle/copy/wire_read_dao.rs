use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn copy_prices(
    db: &mut PgConnection,
    source: &str,
    target: &str,
) -> Result<u64, sqlx::Error> {
    let columns = [
        "organisation_id",
        "gross_amount",
        "gross_total_amount",
        "platform_percent",
        "platform_total_amount",
        "lecturer_net_amount",
        "lecturer_net_total_amount",
        "currency",
        "pricing_mode",
        "regular_percent",
        "senior_percent",
        "policy_version",
        "platform_percent_override",
        "training_components",
        "training_creation_preset",
        "platform_share_per_teaching_day",
        "platform_share_fixed_total",
    ];
    let select = Query::select()
        .expr(uuid(target))
        .columns(columns)
        .from(("private", "lifecycle_prices"))
        .and_where(Expr::col("job_id").eq(uuid(source)))
        .to_owned();
    let mut insert = Query::insert();
    insert
        .into_table(("private", "lifecycle_prices"))
        .columns(std::iter::once("job_id").chain(columns))
        .select_from_checked(select);
    let (sql, args) = statement(&insert);
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
