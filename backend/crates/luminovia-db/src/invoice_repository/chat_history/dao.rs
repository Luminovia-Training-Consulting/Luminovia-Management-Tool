//! History views enforce visibility before any message enters a decryption batch.
use crate::invoice_repository::{
    MAX_PAYMENTS, ReadError,
    builder::{statement, text, uuid, uuid_set},
    period::Cursor,
};
use futures_core::stream::BoxStream;
use sea_query::{Asterisk, Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement};
use sqlx::{Error, PgConnection, postgres::PgRow};
type Rows<'a, T> = BoxStream<'a, Result<T, Error>>;

fn room_query(previews: bool) -> SelectStatement {
    let mut q = Query::select();
    for field in [
        "room_id",
        "job_id",
        "owner_id",
        "physical_at",
        "visible_at",
        "id",
        "empty_room_created_at",
    ] {
        q.expr_as(text(field), field);
    }
    q.columns([
        "kind",
        "title",
        "muted",
        "marked",
        "personal_history_cleared",
        "job_title",
        "peer_title",
    ]);
    if previews {
        q.column("ciphertext");
    }
    q.from(("private", "history_room_activity"))
        .limit(MAX_PAYMENTS as u64 + 1)
        .take()
}
pub(super) fn rooms(db: &mut PgConnection, previews: bool) -> Rows<'_, PgRow> {
    let (sql, args) = statement(&room_query(previews));
    sqlx::query_with(sql, args).fetch(db)
}
pub(super) async fn unread_counts(
    db: &mut PgConnection,
    ids: &[&str],
) -> Result<Vec<(String, i64)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("room_id"))
            .expr(Func::count(Expr::col(Asterisk)).cast_as("bigint"))
            .from(("private", "history_unread_facts"))
            .and_where(uuid_set("room_id", ids))
            .group_by_col("room_id"),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn anchor(db: &mut PgConnection, key: &str) -> Result<Option<String>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("created_at"))
            .from(("private", "history_messages"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("deleted_at").is_null()),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

// Seek against the underlying timestamp and UUID columns, never their text projections.
pub(in crate::invoice_repository) fn seek(
    query: &mut SelectStatement,
    cursor: &Cursor,
    inclusive: bool,
    limit: i64,
) -> Result<(), ReadError> {
    let at = Expr::col(("m", "created_at"));
    let id = Expr::col(("m", "id"));
    match (&cursor.at, &cursor.key) {
        (Some(t), Some(key)) => {
            let boundary = Expr::tuple([
                Expr::val(t.clone()).cast_as("text").cast_as("timestamptz"),
                uuid(key),
            ]);
            let position = Expr::tuple([at, id]);
            query.and_where(if inclusive {
                position.lte(boundary)
            } else {
                position.lt(boundary)
            });
        }
        (None, None) => (),
        _ => return Err(ReadError::BadRequest),
    }
    query
        .order_by(("m", "created_at"), Order::Desc)
        .order_by(("m", "id"), Order::Desc)
        .limit(limit.try_into().map_err(|_| ReadError::BadRequest)?);
    Ok(())
}
pub(super) async fn page(
    db: &mut PgConnection,
    cursor: &Cursor,
    inclusive: bool,
    search: bool,
    batch: i64,
) -> Result<Vec<PgRow>, ReadError> {
    let mut q = Query::select();
    for name in [
        "id",
        "room_id",
        "sender_id",
        "document_id",
        "created_at",
        "edited_at",
        "deleted_at",
    ] {
        q.expr_as(text(name), name);
    }
    q.columns(["sender_name", "ciphertext", "content_version"])
        .from_as(("private", "history_messages"), "m");
    if search {
        q.and_where(Expr::col("deleted_at").is_null());
    }
    seek(&mut q, cursor, inclusive, batch)?;
    let (sql, args) = statement(&q);
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(super) fn reactions<'a>(
    db: &'a mut PgConnection,
    keys: &[String],
) -> Rows<'a, (String, String, i64, bool)> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .column("emoji")
            .expr(Func::count(Expr::col(Asterisk)).cast_as("bigint"))
            .expr(Func::cust("pg_catalog.bool_or").arg(Expr::col("mine")))
            .from(("private", "history_reaction_facts"))
            .and_where(uuid_set("id", keys))
            .group_by_col("id")
            .group_by_col("emoji")
            .order_by("id", Order::Asc)
            .order_by("emoji", Order::Asc),
    );
    sqlx::query_as_with(sql, args).fetch(db)
}
pub(super) async fn replies(db: &mut PgConnection, keys: &[String]) -> Result<Vec<PgRow>, Error> {
    let mut q = Query::select();
    for field in ["child_id", "id", "room_id"] {
        q.expr_as(Expr::col(("p", field)).cast_as("text"), field);
    }
    let (sql, args) = statement(
        q.expr_as(Expr::col(("m", "id")).cast_as("text"), "message_id")
            .columns([
                ("m", "content_version"),
                ("p", "sender_name"),
                ("p", "ciphertext"),
            ])
            .from_as(("private", "history_messages"), "m")
            .join_as(
                JoinType::LeftJoin,
                ("private", "history_parents"),
                "p",
                Expr::col(("p", "child_id")).equals(("m", "id")),
            )
            .and_where(
                Expr::col(("m", "id")).eq(sea_query::extension::postgres::PgFunc::any(
                    Expr::val(keys.to_vec()).cast_as("text[]").cast_as("uuid[]"),
                )),
            ),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn pins(db: &mut PgConnection) -> Result<Vec<PgRow>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("room_id"), "room_id")
            .expr_as(text("created_at"), "created_at")
            .columns(["sender_name", "ciphertext"])
            .from_as(("private", "history_topic_pins"), "p")
            .order_by(("p", "pinned_at"), Order::Desc)
            .order_by(("p", "id"), Order::Asc),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) async fn lock_pinner(db: &mut PgConnection) -> Result<(), ReadError> {
    for (view, key) in [
        ("history_write_profile", "id"),
        ("history_write_roles", "role"),
        ("history_write_room", "id"),
        ("history_write_member", "room_id"),
    ] {
        let mut q = Query::select();
        q.column(key).from(("private", view));
        if key == "role" {
            q.order_by(key, Order::Asc);
        }
        let (sql, args) = statement(q.lock_shared());
        if sqlx::query_with(sql, args)
            .fetch_all(&mut *db)
            .await?
            .is_empty()
        {
            return Err(ReadError::Denied);
        }
    }
    Ok(())
}
pub(super) async fn pin_limit(db: &mut PgConnection) -> Result<bool, Error> {
    const CAPACITY: u64 = 50;
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::Constant(1.into()))
            .from(("private", "history_pin_facts"))
            .limit(1)
            .offset(CAPACITY - 1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lightweight_room_list_omits_encrypted_content() {
        for flag in [true, false] {
            assert_eq!(
                statement(&room_query(flag)).0.0.contains("ciphertext"),
                flag
            );
        }
    }
    #[test]
    fn seek_requires_complete_bound_tuple() {
        let mut cursor = Cursor {
            at: Some("time-probe".into()),
            key: None,
            limit: 8,
        };
        assert!(seek(&mut Query::select(), &cursor, false, 8).is_err());
        cursor.key = Some("id-probe".into());
        for inclusive in [true, false] {
            let mut query = Query::select();
            query
                .column("id")
                .from_as(("private", "history_messages"), "m");
            seek(&mut query, &cursor, inclusive, 8).unwrap();
            let sql = statement(&query).0.0;
            assert_eq!(sql.contains("<="), inclusive);
            assert!(!sql.contains("-probe"));
        }
    }
}
