//! Bound writes for the whole-assignment release workflow.
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, Query};
use sqlx::{Error, PgConnection};

pub(super) async fn transfer_rooms(db: &mut PgConnection, teacher: &str) -> Result<(), Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "release_write_rooms"))
            .value("owner_id", Expr::from(Func::cust("auth.uid")))
            .and_where(Expr::col("owner_id").eq(uuid(teacher))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn event(db: &mut PgConnection, claim: &str, kind: &str) -> Result<(), Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "release_write_events"))
            .columns(["claim_id", "actor_id", "event_type"])
            .values_panic([
                uuid(claim),
                Func::cust("auth.uid").into(),
                Expr::val(kind.to_owned()),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn release_slots(db: &mut PgConnection, now: &str) -> Result<(), Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "release_write_slots"))
            .value(
                "released_at",
                Expr::val(now.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .and_where(Expr::col("released_at").is_null()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
