//! Keep a notice only if the corresponding receipt was successfully reserved.
use super::Result;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, Keyword, OnConflict, Query};
use sqlx::{Connection, PgConnection};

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

/// Reserve an additional confirmed-lecturer notification without creating a
/// duplicate `private.customer_order_receipts` row (`claim_id` is UNIQUE).
pub(super) async fn reserve_notice(
    db: &mut PgConnection,
    user: &str,
    kind: &str,
    key: &str,
) -> Result<Option<(String, String)>> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "order_notices"))
            .columns(["user_id", "kind", "resource_id"])
            .values_panic([uuid(user), Expr::val(kind), uuid(key)])
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .returning(Query::returning().exprs([text("id"), text("created_at")])),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}
