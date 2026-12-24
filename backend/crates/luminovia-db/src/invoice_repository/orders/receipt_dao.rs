//! Keep a notice only if the corresponding receipt was successfully reserved.
use super::Result;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Keyword, OnConflict, Query};
use sqlx::{Connection, PgConnection};

fn timestamptz(value: &str) -> Expr {
    Expr::val(value.to_owned())
        .cast_as("text")
        .cast_as("timestamptz")
}

pub(super) async fn reserve(
    db: &mut PgConnection,
    user: &str,
    kind: &str,
    key: &str,
    org: &str,
    submitted: bool,
) -> Result<Option<(String, String)>> {
    let mut tx = db.begin().await?;
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "order_notices"))
            .columns(["user_id", "kind", "resource_id"])
            .values_panic([uuid(user), Expr::val(kind), uuid(key)])
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .returning(Query::returning().exprs([text("id"), text("created_at")])),
    );
    let inserted: Option<(String, String)> = sqlx::query_as_with(sql, args)
        .fetch_optional(&mut *tx)
        .await?;
    if let Some((notice, _)) = &inserted {
        let empty = Expr::Keyword(Keyword::Null);
        let (request, claim) = if submitted {
            (uuid(key), empty)
        } else {
            (empty, uuid(key))
        };
        let (sql, args) = statement(
            Query::insert()
                .into_table(("private", "order_records"))
                .columns([
                    "notification_id",
                    "organisation_id",
                    "request_id",
                    "claim_id",
                ])
                .values_panic([uuid(notice), uuid(org), request, claim])
                .on_conflict(OnConflict::new().do_nothing().to_owned()),
        );
        if sqlx::query_with(sql, args)
            .execute(&mut *tx)
            .await?
            .rows_affected()
            == 0
        {
            tx.rollback().await?;
            return Ok(None);
        }
    }
    tx.commit().await?;
    Ok(inserted)
}

/// Reserve additional confirmed-lecturer notifications without creating a
/// duplicate `private.customer_order_receipts` row (`claim_id` is UNIQUE).
pub(super) async fn reserve_notices(
    db: &mut PgConnection,
    users: &[&str],
    kind: &str,
    key: &str,
) -> Result<Vec<(String, String)>> {
    if users.is_empty() {
        return Ok(Vec::new());
    }
    let mut query = Query::insert();
    query
        .into_table(("private", "order_notices"))
        .columns(["user_id", "kind", "resource_id"])
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .returning(Query::returning().exprs([text("id"), text("created_at")]));
    for user in users {
        query.values_panic([uuid(user), Expr::val(kind), uuid(key)]);
    }
    let (sql, args) = statement(&query);
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

/// Queue email notifications for all approved order notices in one INSERT.
pub(super) async fn queue_order_mails(db: &mut PgConnection, items: &[(&str, &str)]) -> Result<()> {
    if items.is_empty() {
        return Ok(());
    }
    let mut query = Query::insert();
    query
        .into_table(("private", "order_mail"))
        .columns(["notification_id", "occurrence_at"]);
    for (notice, at) in items {
        query.values_panic([uuid(notice), timestamptz(at)]);
    }
    let (sql, args) = statement(&query);
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
