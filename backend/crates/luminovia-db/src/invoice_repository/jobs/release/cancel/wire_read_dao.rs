//! Unlocked cancellation projections on the caller's authorized connection.
use crate::invoice_repository::builder::{statement, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

/// Count the bounded set of confirmed claims for the reopening audit.
pub(super) async fn occupied(db: &mut PgConnection, job: &str) -> Result<usize, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "publication_claims"))
            .and_where(Expr::col("job_id").eq(uuid(job)))
            .and_where(Expr::col("status").eq(Expr::Constant("confirmed".into())))
            .limit(50001),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?.len())
}

pub(super) async fn visible(db: &mut PgConnection, key: &str) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select().expr(Expr::exists(
            Query::select()
                .column("id")
                .from(("private", "release_claims_v2"))
                .and_where(Expr::col("id").eq(uuid(key)))
                .to_owned(),
        )),
    );
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

pub(super) async fn remove(
    db: &mut PgConnection,
    room: &str,
    at: String,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "release_write_members"))
            .value(
                "removed_at",
                Expr::val(at).cast_as("text").cast_as("timestamptz"),
            )
            .and_where(Expr::col("room_id").eq(uuid(room)))
            .and_where(Expr::col("removed_at").is_null()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn remove_many(
    db: &mut PgConnection,
    rooms: &[String],
    at: String,
) -> Result<(), sqlx::Error> {
    if rooms.is_empty() {
        return Ok(());
    }
    let (sql, args) = statement(
        Query::update()
            .table(("private", "release_write_members"))
            .value(
                "removed_at",
                Expr::val(at).cast_as("text").cast_as("timestamptz"),
            )
            .and_where(uuid_set("room_id", rooms))
            .and_where(Expr::col("removed_at").is_null()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
