//! Scoped queries for course exchange intake.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query, extension::postgres::PgFunc};
use sqlx::{Error, PgConnection};

pub(super) async fn topics(
    db: &mut PgConnection,
    kinds: Vec<&str>,
) -> Result<Vec<(String, String, String, String)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .columns(["kind", "label_de", "label_en"])
            .from(("private", "import_topics"))
            .and_where(
                Expr::col("kind").eq(PgFunc::any(
                    Expr::val(kinds.into_iter().map(str::to_owned).collect::<Vec<_>>())
                        .cast_as("text[]"),
                )),
            )
            .limit(50001),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

pub(super) async fn budget(
    db: &mut PgConnection,
    template: &str,
    amount: String,
    currency: &str,
    unit: &str,
) -> Result<(), Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "import_budget"))
            .columns(["template_id", "amount", "currency", "rate_unit"])
            .values_panic([
                uuid(template),
                Expr::val(amount).cast_as("text").cast_as("numeric"),
                Expr::val(currency),
                Expr::val(unit),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
