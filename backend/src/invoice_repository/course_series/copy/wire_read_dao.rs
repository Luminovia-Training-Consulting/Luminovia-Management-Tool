use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn slots(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("starts_at").cast_as("text"))
            .expr(Expr::col("ends_at").cast_as("text"))
            .expr(Expr::col("config").cast_as("text"))
            .from(("private", "copy_slots"))
            .order_by_expr(Expr::col("starts_at").cast_as("timestamptz"), Order::Asc)
            .order_by("id", Order::Asc)
            .limit(61),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

// Expand both arrays together in PostgreSQL so each session receives its
// corresponding configuration in one atomic insert.
pub(super) async fn insert_overrides(
    db: &mut PgConnection,
    ids: &[String],
    configs: Vec<String>,
) -> Result<u64, sqlx::Error> {
    let rows = Query::select()
        .expr(
            Expr::from(
                Func::cust("pg_catalog.unnest").arg(Expr::val(ids.to_vec()).cast_as("text[]")),
            )
            .cast_as("uuid"),
        )
        .expr(
            Expr::from(Func::cust("pg_catalog.unnest").arg(Expr::val(configs).cast_as("text[]")))
                .cast_as("jsonb"),
        )
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "copy_write_overrides"))
            .columns(["course_session_id", "config"])
            .select_from(rows)
            .expect("fixed override projection"),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
