use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query, UpdateStatement};
use sqlx::PgConnection;

async fn update(db: &mut PgConnection, q: &UpdateStatement) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(q);
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

pub(super) async fn owner(
    db: &mut PgConnection,
    room: &str,
    next: Option<String>,
) -> Result<u64, sqlx::Error> {
    update(
        db,
        Query::update()
            .table(("private", "release_write_rooms"))
            .value("owner_id", Expr::val(next).cast_as("text").cast_as("uuid"))
            .and_where(Expr::col("id").eq(uuid(room))),
    )
    .await
}

pub(super) async fn clear_assignment(
    db: &mut PgConnection,
    room: &str,
) -> Result<u64, sqlx::Error> {
    update(
        db,
        Query::update()
            .table(("private", "release_write_origins"))
            .value("assignment", false)
            .and_where(Expr::col("room_id").eq(uuid(room))),
    )
    .await
}
