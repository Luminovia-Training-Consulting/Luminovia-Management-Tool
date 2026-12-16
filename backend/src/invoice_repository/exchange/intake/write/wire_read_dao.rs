//! Scoped queries for course exchange intake.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Query, extension::postgres::PgFunc};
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

pub(super) async fn staffing(db: &mut PgConnection, run: &str, teacher: &str) -> Result<(), Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "import_staffing"))
            .columns(["transaction_id", "course_run_id", "lecturer_id"])
            .values_panic([
                Func::cust("pg_catalog.pg_current_xact_id").into(),
                uuid(run),
                uuid(teacher),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn clear_staffing(
    db: &mut PgConnection,
    run: &str,
    teacher: &str,
) -> Result<(), Error> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "import_staffing"))
            .and_where(Expr::col("course_run_id").eq(uuid(run)))
            .and_where(Expr::col("lecturer_id").eq(uuid(teacher))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
