use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn remove(db: &mut PgConnection, template: &str) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "edit_budget"))
            .and_where(Expr::col("template_id").eq(uuid(template))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn save(
    db: &mut PgConnection,
    template: &str,
    amount: &str,
    currency: &str,
    unit: &str,
    exists: bool,
) -> Result<(), sqlx::Error> {
    let (sql, args) = if exists {
        statement(
            Query::update()
                .table(("private", "edit_budget"))
                .value(
                    "amount",
                    Expr::val(amount.to_owned())
                        .cast_as("text")
                        .cast_as("numeric"),
                )
                .value("currency", currency)
                .value("rate_unit", unit)
                .and_where(Expr::col("template_id").eq(uuid(template))),
        )
    } else {
        statement(
            Query::insert()
                .into_table(("private", "edit_budget"))
                .columns(["template_id", "amount", "currency", "rate_unit"])
                .values_panic([
                    uuid(template),
                    Expr::val(amount.to_owned())
                        .cast_as("text")
                        .cast_as("numeric"),
                    Expr::val(currency),
                    Expr::val(unit),
                ]),
        )
    };
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
