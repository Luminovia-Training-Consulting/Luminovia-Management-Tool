//! Queries for the integration worker's scoped transaction.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, LockType, Query};
use sqlx::{PgConnection, postgres::PgQueryResult};

pub(super) async fn key_lock(
    db: &mut PgConnection,
) -> Result<Option<sqlx::postgres::PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(
                Expr::col("window_requests").cast_as("integer"),
                "window_requests",
            )
            .expr_as(text("window_started_at"), "window_started_at")
            .from(("private", "ciw_key"))
            .lock(LockType::Update),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn charge(
    db: &mut PgConnection,
    start: String,
    next: i32,
    used: &str,
) -> Result<PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "ciw_key"))
            .value(
                "window_started_at",
                Expr::val(start).cast_as("text").cast_as("timestamptz"),
            )
            .value("window_requests", next)
            .value(
                "last_used_at",
                Expr::val(used).cast_as("text").cast_as("timestamptz"),
            ),
    );
    sqlx::query_with(sql, args).execute(db).await
}

pub(super) async fn rooms(db: &mut PgConnection) -> Result<Vec<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .from(("private", "ciw_rooms"))
            .order_by(("ciw_rooms", "id"), sea_query::Order::Asc)
            .lock(LockType::Update),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}

pub(super) async fn origin_update(
    db: &mut PgConnection,
    room: &str,
    manual: bool,
    unknown: bool,
) -> Result<PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "ciw_origins"))
            .value("assignment", Expr::Constant(true.into()))
            .value("manual", manual)
            .value("unknown", unknown)
            .and_where(Expr::col("room_id").eq(uuid(room))),
    );
    sqlx::query_with(sql, args).execute(db).await
}

pub(super) async fn origin_insert(
    db: &mut PgConnection,
    room: &str,
    user: &str,
    live: bool,
) -> Result<PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "ciw_origins"))
            .columns(["room_id", "user_id", "assignment", "unknown"])
            .values_panic([
                uuid(room),
                uuid(user),
                Expr::Constant(true.into()),
                Expr::val(live),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await
}

pub(super) async fn member_update(
    db: &mut PgConnection,
    room: &str,
    joined: String,
) -> Result<PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "ciw_members"))
            .value(
                "joined_at",
                Expr::val(joined).cast_as("text").cast_as("timestamptz"),
            )
            .value("removed_at", Expr::Constant(Option::<String>::None.into()))
            .and_where(Expr::col("room_id").eq(uuid(room))),
    );
    sqlx::query_with(sql, args).execute(db).await
}

pub(super) async fn index(
    db: &mut PgConnection,
    after: Option<&str>,
    limit: u8,
) -> Result<Vec<sqlx::postgres::PgRow>, sqlx::Error> {
    let mut q = Query::select();
    q.expr_as(text("id"), "id")
        .columns(["title", "time_zone"])
        .from(("private", "ciw_index"));
    if let Some(cursor) = after {
        q.and_where(Expr::col("id").gt(uuid(cursor)));
    }
    let (sql, args) = statement(
        q.order_by(("ciw_index", "id"), sea_query::Order::Asc)
            .limit(u64::from(limit) + 1),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn report(db: &mut PgConnection) -> Result<Vec<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::val("session").cast_as("text"))
            .from(("private", "ciw_sessions"))
            .union(
                sea_query::UnionType::All,
                Query::select()
                    .expr(text("status"))
                    .from(("private", "ciw_report"))
                    .take(),
            ),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}
