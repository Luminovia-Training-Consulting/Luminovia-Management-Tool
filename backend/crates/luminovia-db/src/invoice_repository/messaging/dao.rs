//! Room visibility and locking are scoped by the caller's transaction.
use crate::invoice_repository::builder::{statement, text, uuid};
use futures_core::stream::BoxStream;
use sea_query::{Expr, ExprTrait, LockType, Order, Query, UpdateStatement};
use sqlx::{Error, PgConnection};
const LIMIT: u64 = super::LIMIT as u64;
pub(super) fn contacts(
    db: &mut PgConnection,
) -> BoxStream<'_, Result<(String, String, String), Error>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .column("display_name")
            .expr(text("role"))
            .from_as(("private", "messaging_contacts"), "c")
            .order_by("display_name", Order::Asc)
            .order_by(("c", "id"), Order::Asc)
            .order_by(("c", "role"), Order::Asc),
    );
    sqlx::query_as_with(sql, args).fetch(db)
}
pub(super) async fn mentions(
    db: &mut PgConnection,
    room: &str,
) -> Result<Vec<(String, String, bool, bool)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("user_id"))
            .columns(["display_name", "general_staff", "management"])
            .from(("private", "messaging_members"))
            .and_where(Expr::col("room_id").eq(uuid(room)))
            .and_where(Expr::col("active"))
            .and_where(Expr::col("own").not())
            .order_by("display_name", Order::Asc)
            .order_by("user_id", Order::Asc)
            .limit(LIMIT),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn peers(
    db: &mut PgConnection,
) -> Result<Vec<(String, String, String, String)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("m", "room_id")).cast_as("text"))
            .expr(Expr::col(("c", "id")).cast_as("text"))
            .column(("c", "display_name"))
            .column(("c", "role"))
            .from_as(("private", "messaging_members"), "m")
            .join_as(
                sea_query::JoinType::InnerJoin,
                ("private", "messaging_contacts"),
                "c",
                Expr::col(("c", "id")).equals(("m", "user_id")),
            )
            .and_where(Expr::col(("m", "active")))
            .and_where(Expr::col(("m", "own")).not())
            .limit(LIMIT),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) enum Rooms {
    Archived,
    Pinned,
}
impl Rooms {
    pub(super) async fn list(self, db: &mut PgConnection) -> Result<Vec<String>, Error> {
        let mut q = Query::select();
        q.expr(text("id")).from(("private", "messaging_rooms"));
        match self {
            Self::Archived => q
                .and_where(Expr::col("personal_archived"))
                .and_where(Expr::col("kind").cast_as("text").is_in(["dm", "topic"])),
            Self::Pinned => q
                .and_where(Expr::col("pinned"))
                .order_by("pinned_rank", Order::Asc),
        };
        let (sql, args) = statement(q.order_by("id", Order::Asc).limit(LIMIT));
        sqlx::query_scalar_with(sql, args).fetch_all(db).await
    }
}
pub(super) async fn position(
    db: &mut PgConnection,
    room: &str,
    message: Option<&str>,
) -> Result<Option<(String, String)>, Error> {
    let mut q = Query::select();
    q.expr(text("created_at"))
        .expr(text("id"))
        .from_as(("private", "messaging_positions"), "m")
        .and_where(Expr::col("room_id").eq(uuid(room)));
    if let Some(key) = message {
        q.and_where(Expr::col("id").eq(uuid(key)));
    }
    let (sql, args) = statement(
        q.order_by(("m", "created_at"), Order::Desc)
            .order_by(("m", "id"), Order::Desc)
            .limit(1),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}
fn advance(room: &str, stamp: &str, key: &str) -> UpdateStatement {
    let time = Expr::val(stamp.to_owned())
        .cast_as("text")
        .cast_as("timestamptz");
    Query::update()
        .table(("private", "messaging_write_positions"))
        .value("last_read_at", time.clone())
        .value("last_read_message_id", uuid(key))
        .and_where(Expr::col("room_id").eq(uuid(room)))
        .and_where(
            Expr::tuple([Expr::col("last_read_at"), Expr::col("last_read_message_id")])
                .lt(Expr::tuple([time, uuid(key)])),
        )
        .take()
}
pub(super) async fn mark(
    db: &mut PgConnection,
    room: &str,
    stamp: &str,
    key: &str,
) -> Result<(), Error> {
    let (sql, args) = statement(&advance(room, stamp, key));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn ranks(db: &mut PgConnection) -> Result<Vec<i64>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("pinned_rank").cast_as("bigint"))
            .from(("private", "messaging_pin_ranks"))
            .and_where(Expr::col("pinned_rank").is_not_null())
            .limit(LIMIT),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}
fn pair(a: &str, b: &str) -> Expr {
    Expr::col("room_id")
        .eq(uuid(a))
        .or(Expr::col("room_id").eq(uuid(b)))
}
pub(super) async fn lock_pair(
    db: &mut PgConnection,
    a: &str,
    b: &str,
) -> Result<Vec<(String, Option<i64>)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("room_id"))
            .expr(Expr::col("pinned_rank").cast_as("bigint"))
            .from(("private", "messaging_write_pins"))
            .and_where(pair(a, b))
            .and_where(Expr::col("pinned"))
            .order_by("room_id", Order::Asc)
            .lock(LockType::Update),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn swap(
    db: &mut PgConnection,
    a: &str,
    rank_a: i64,
    b: &str,
    rank_b: i64,
) -> Result<u64, Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "messaging_write_pins"))
            .value(
                "pinned_rank",
                Expr::case(Expr::col("room_id").eq(uuid(a)), rank_b).finally(rank_a),
            )
            .and_where(pair(a, b))
            .and_where(Expr::col("pinned")),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
#[test]
fn markers_advance_lexicographically() {
    let (sql, _) = statement(&advance("room", "time", "key"));
    assert!(
        sql.0
            .contains(r#"("last_read_at", "last_read_message_id") < ("#)
    );
    assert!(!sql.0.contains("key"));
}
