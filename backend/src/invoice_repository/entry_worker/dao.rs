//! Bound operations on service-only views. The caller establishes the worker context.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, OnConflict, Order, Query};
use sqlx::{Error, PgConnection};

fn time(value: String) -> Expr {
    Expr::val(value).cast_as("text").cast_as("timestamptz")
}

pub(super) async fn edition(
    db: &mut PgConnection,
    operation: &'static str,
) -> Result<Option<String>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("edition"))
            .from(("private", "entry_worker_scope"))
            .and_where(Expr::col("operation").eq(operation)),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
pub(super) async fn start_window(
    db: &mut PgConnection,
    digest: &str,
    now: &str,
) -> Result<bool, Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "entry_worker_budget"))
            .columns(["identifier_hash", "window_start", "attempts"])
            .values_panic([
                Expr::val(digest.to_owned()),
                time(now.to_owned()),
                Expr::val(1),
            ])
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
pub(super) async fn lock_window(
    db: &mut PgConnection,
    digest: &str,
) -> Result<Option<(String, i32)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("window_start"))
            .expr(Expr::col("attempts").cast_as("int"))
            .from(("private", "entry_worker_budget"))
            .and_where(Expr::col("identifier_hash").eq(digest.to_owned()))
            .lock_exclusive(),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}
pub(super) async fn record_mail(
    db: &mut PgConnection,
    id: &str,
    creation: &str,
    event: &'static str,
    now: String,
) -> Result<bool, Error> {
    let entry = Query::select()
        .expr(uuid(id))
        .column("actor_id")
        .expr(Expr::val(event))
        .column("auth_user_id")
        .expr(time(now))
        .from(("private", "entry_worker_creation"))
        .and_where(Expr::col("id").eq(uuid(creation)))
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "entry_worker_activity"))
            .columns(["id", "actor_id", "action", "resource_id", "created_at"])
            .select_from(entry)
            .expect("fixed activity fields"),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
pub(super) async fn recent(db: &mut PgConnection, day: String) -> Result<Vec<String>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("received_at"))
            .from_as(("private", "entry_worker_recent"), "e")
            .and_where(Expr::col("received_at").gt(time(day)))
            .order_by(("e", "received_at"), Order::Desc)
            .limit(100),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}
pub(super) async fn received(db: &mut PgConnection, id: &str) -> Result<(), Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "entry_worker_events"))
            .columns(["enquiry_id", "action"])
            .values_panic([uuid(id), Expr::Constant("received".into())]),
    );
    sqlx::query_with(sql, args).execute(&mut *db).await?;
    let recipients = Query::select()
        .column("id")
        .expr(Expr::Constant("website_enquiry".into()))
        .expr(uuid(id))
        .from(("private", "entry_worker_recipients"))
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "entry_worker_notice"))
            .columns(["user_id", "kind", "resource_id"])
            .select_from(recipients)
            .expect("fixed notice fields")
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
