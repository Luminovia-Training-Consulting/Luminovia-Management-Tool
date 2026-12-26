use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use futures_core::stream::BoxStream;
use sea_query::{Expr, ExprTrait, Func, Order, Query};
use sqlx::PgConnection;

pub(super) async fn teachers(
    db: &mut PgConnection,
    limit: i64,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .column("display_name")
            .from(("private", "exchange_teachers"))
            .and_where(Expr::col("display_name").is_not_null())
            .limit(u64::try_from(limit).unwrap_or(0)),
    );
    sqlx::query_as_with::<_, (String, String), _>(sql, args)
        .fetch_all(db)
        .await
}

pub(super) async fn assigned(
    db: &mut PgConnection,
    jobs: &[&str],
    runs: &[&str],
    account: Option<&str>,
    name: &str,
) -> Result<bool, sqlx::Error> {
    let lecturer = match account {
        Some(id) => Expr::col("lecturer_id").eq(uuid(id)),
        None => Expr::from(Func::cust("pg_catalog.btrim").arg(Expr::col("display_name")))
            .eq(name.to_owned()),
    };
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "plan_cat_assigned"))
            .and_where(uuid_set("id", jobs).or(uuid_set("course_run_id", runs)))
            .and_where(lecturer)
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) fn request_sessions<'a>(
    db: &'a mut PgConnection,
    ids: &[String],
) -> BoxStream<'a, Result<(String, Option<String>), sqlx::Error>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("sessions"))
            .from(("private", "exchange_requests"))
            .and_where(uuid_set("id", ids))
            .order_by("id", Order::Asc),
    );
    sqlx::query_as_with(sql, args).fetch(db)
}
