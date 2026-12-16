//! Allocation writes use the caller's transaction.
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, Keyword, Query};
use sqlx::PgConnection;

pub(super) async fn confirmed_event(db: &mut PgConnection, claim: &str) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "allocate_events"))
            .columns(["claim_id", "actor_id", "event_type"])
            .values_panic([
                uuid(claim),
                Func::cust("auth.uid").into(),
                Expr::Constant("confirmed".into()),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn room_owner(
    db: &mut PgConnection,
    person: &str,
    room: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "allocate_rooms"))
            .value("owner_id", uuid(person))
            .and_where(Expr::col("id").eq(uuid(room)))
            .and_where(Expr::col("owner_id").is_null()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn origin(
    db: &mut PgConnection,
    room: &str,
    person: &str,
    active: bool,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "allocate_origins"))
            .columns(["room_id", "user_id", "assignment", "unknown"])
            .values_panic([
                uuid(room),
                uuid(person),
                Expr::Constant(true.into()),
                Expr::val(active),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn assign_origin(
    db: &mut PgConnection,
    room: &str,
    active: bool,
) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "allocate_origins"))
            .value("assignment", Expr::Constant(true.into()))
            .value("manual", Expr::col("manual").and(Expr::val(active)))
            .value("unknown", Expr::col("unknown").and(Expr::val(active)))
            .and_where(Expr::col("room_id").eq(uuid(room))),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

pub(super) async fn rejoin(
    db: &mut PgConnection,
    room: &str,
    joined_at: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "allocate_members"))
            .value("removed_at", Expr::Keyword(Keyword::Null))
            .value(
                "joined_at",
                Expr::val(joined_at.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .and_where(Expr::col("room_id").eq(uuid(room))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
