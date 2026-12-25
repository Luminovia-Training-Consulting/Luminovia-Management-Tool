use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Func, Order, Query};
use sqlx::{Error, PgConnection, postgres::PgRow};
fn at(s: String) -> Expr {
    Expr::val(s).cast_as("text").cast_as("timestamptz")
}
pub(super) async fn messages(
    db: &mut PgConnection,
    before: Option<(String, String)>,
    limit: u64,
) -> Result<Vec<PgRow>, Error> {
    let mut q = Query::select();
    q.expr_as(text("id"), "id")
        .columns(["body", "display_name"])
        .expr_as(text("created_at"), "created_at")
        .expr_as(text("edited_at"), "edited_at")
        .from(("private", "archives_live"));
    if let Some((date, key)) = before {
        q.and_where(
            Expr::tuple([Expr::col("created_at"), Expr::col("id")])
                .lt(Expr::tuple([at(date), uuid(&key)])),
        );
    }
    let (sql, args) = statement(
        q.order_by(("archives_live", "created_at"), Order::Desc)
            .order_by(("archives_live", "id"), Order::Desc)
            .limit(limit + 1),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) async fn replies(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<(String, String)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("message_id"))
            .expr(text("reply_to_id"))
            .from(("private", "archives_replies"))
            .and_where(uuid_set("message_id", ids))
            .and_where(uuid_set("reply_to_id", ids)),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn save(
    db: &mut PgConnection,
    room: &str,
    request: &str,
    hash: String,
    size: i32,
    source: &str,
    captured: &str,
) -> Result<String, Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "archives_write_archive"))
            .columns([
                "owner_id",
                "room_id",
                "request_id",
                "fingerprint",
                "byte_count",
                "source",
                "source_exported_at",
            ])
            .values_panic([
                crate::invoice_repository::builder::auth_uid(),
                uuid(room),
                uuid(request),
                Expr::val(hash),
                Expr::val(size),
                Expr::val(source),
                at(captured.to_owned()),
            ])
            .returning(Query::returning().exprs([text("id")])),
    );
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
pub(super) async fn entries(
    db: &mut PgConnection,
    id: &str,
    ids: Vec<String>,
    ciphertext: Vec<String>,
) -> Result<u64, Error> {
    let positions = (1..=ids.len() as i32).collect::<Vec<_>>();
    let rows = Query::select()
        .expr(uuid(id))
        .expr(Func::cust("unnest").arg(Expr::val(positions).cast_as("integer[]")))
        .expr(Func::cust("unnest").arg(Expr::val(ids).cast_as("text[]").cast_as("uuid[]")))
        .expr(Func::cust("unnest").arg(Expr::val(ciphertext).cast_as("text[]")))
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "archives_write_entry"))
            .columns(["archive_id", "position", "message_id", "ciphertext"])
            .select_from_checked(rows),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
