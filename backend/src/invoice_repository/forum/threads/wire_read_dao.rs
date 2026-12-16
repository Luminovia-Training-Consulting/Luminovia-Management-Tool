use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, OnConflict, Order, Query};
use sqlx::PgConnection;

pub(super) async fn replies(
    db: &mut PgConnection,
    thread: &str,
) -> Result<Vec<(String, bool)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(Expr::col("deleted_at").is_null())
            .from_as(("private", "forum_entries"), "p")
            .and_where(Expr::col("thread_id").eq(uuid(thread)))
            .order_by(("p", "created_at"), Order::Asc)
            .order_by(("p", "id"), Order::Asc)
            .limit(500),
    );
    sqlx::query_as_with::<_, (String, bool), _>(sql, args)
        .fetch_all(db)
        .await
}

pub(super) async fn subscribe(db: &mut PgConnection, thread: &str) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "forum_self_subscription"))
            .columns(["thread_id", "user_id"])
            .values_panic([uuid(thread), Func::cust("auth.uid").into()])
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
