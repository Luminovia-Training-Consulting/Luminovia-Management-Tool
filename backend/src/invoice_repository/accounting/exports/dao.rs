use super::{DENIED, PgConnection, PgRow, Result, Source, Value};
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Func, Order, Query};

pub(super) async fn snapshot(db: &mut PgConnection, key: &str) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .column("source")
            .expr(Expr::col("invoice_ids").cast_as("text[]"))
            .expr(text("records"))
            .expr(text("created_at"))
            .columns(["sha256", "requires_gross"])
            .from(("private", "register_snapshots"))
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn lock_writer(db: &mut PgConnection) -> Result<()> {
    crate::invoice_repository::row_dao::register_write_account()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::context_dao::Lock::actor("accounting-actor:", "")
        .acquire(db)
        .await?;
    Ok(())
}

pub(super) async fn prior(db: &mut PgConnection, token: &str) -> Result<Option<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("payload"))
            .expr(text("result"))
            .from(("private", "register_write_operations"))
            .and_where(Expr::col("request_id").eq(uuid(token))),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn lock_invoices(
    db: &mut PgConnection,
    source: Source,
    keys: &[String],
) -> Result<bool> {
    let view = if source.customer() {
        "register_write_customer"
    } else {
        "register_write_lecturer"
    };
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", view))
            .and_where(uuid_set("id", keys))
            .order_by("id", Order::Asc)
            .lock_exclusive(),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?.len() == keys.len())
}

pub(super) async fn existing(
    db: &mut PgConnection,
    source: Source,
    checksum: &str,
) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .from(("private", "register_snapshots"))
            .and_where(Expr::col("source").eq(source.name()))
            .and_where(Expr::col("sha256").eq(checksum.to_owned())),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn insert(
    db: &mut PgConnection,
    source: Source,
    gross: bool,
    keys: &[String],
    records: &Value,
    checksum: &str,
) -> Result<String> {
    let ids = Expr::val(keys.to_vec()).cast_as("text[]").cast_as("uuid[]");
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "register_write_snapshots"))
            .columns([
                "actor_id",
                "source",
                "requires_gross",
                "invoice_ids",
                "records",
                "sha256",
            ])
            .values_panic([
                Func::cust("auth.uid").into(),
                Expr::val(source.name()),
                Expr::val(gross),
                ids,
                Expr::val(records.to_string())
                    .cast_as("text")
                    .cast_as("jsonb"),
                Expr::val(checksum.to_owned()),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn record_operation(
    db: &mut PgConnection,
    token: &str,
    payload: &Value,
    result: &Value,
) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "register_write_operations"))
            .columns(["actor_id", "request_id", "payload", "result"])
            .values_panic([
                Func::cust("auth.uid").into(),
                uuid(token),
                Expr::val(payload.to_string())
                    .cast_as("text")
                    .cast_as("jsonb"),
                Expr::val(result.to_string())
                    .cast_as("text")
                    .cast_as("jsonb"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn audit(db: &mut PgConnection, key: &str, details: &Value) -> Result<()> {
    crate::invoice_repository::journal_dao::register_write_audit(db, key, &(details.to_string()))
        .await?;
    Ok(())
}

pub(super) async fn created(db: &mut PgConnection, key: &str) -> Result<String> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("created_at"))
            .from(("private", "register_snapshots"))
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}
