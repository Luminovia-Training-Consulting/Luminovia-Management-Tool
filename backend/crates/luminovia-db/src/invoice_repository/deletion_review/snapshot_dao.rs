//! Only fixed projections may supply the ordered deletion-plan fingerprints.
use futures_core::Stream;
use sea_query::{Expr, ExprTrait, Func, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};
use std::pin::Pin;
pub(super) fn ordered<'a>(
    db: &'a mut PgConnection,
    owner: Option<&str>,
) -> Pin<Box<dyn Stream<Item = sqlx::Result<PgRow>> + Send + 'a>> {
    let mut select = Query::select();
    if let Some(id) = owner {
        select
            .expr(
                Func::cust("pg_catalog.to_jsonb")
                    .arg(Expr::col("r"))
                    .cast_as("text"),
            )
            .from_as(("public", "chat_rooms"), "r")
            .and_where(
                Expr::col(("r", "owner_id")).eq(crate::invoice_repository::builder::uuid(id)),
            )
            .order_by(("r", "id"), Order::Asc);
    } else {
        select
            .column("review_hash")
            .from(("private", "deletion_account_audit"))
            .order_by("review_hash", Order::Asc);
    }
    select.limit(super::LIMIT as u64 + 1);
    let (sql, args) = crate::invoice_repository::builder::statement(&select);
    sqlx::query_with(sql, args).fetch(db)
}

pub(super) async fn privileges(
    db: &mut PgConnection,
    names: &[&str],
) -> super::Result<Vec<(i64, bool)>> {
    use crate::invoice_repository::builder::statement;
    // Deduplicate catalogue lookups while preserving every input position.
    let mut names_by_key = names.to_vec();
    names_by_key.sort_unstable();
    names_by_key.dedup();
    let input = Query::select()
        .expr_as(
            Func::cust("pg_catalog.unnest").arg(
                Expr::val(
                    names_by_key
                        .iter()
                        .map(|name| name.to_string())
                        .collect::<Vec<_>>(),
                )
                .cast_as("text[]"),
            ),
            "name",
        )
        .take();
    let rel = Expr::col("name").cast_as("regclass");
    let (sql, args) = statement(
        Query::select()
            .column("name")
            .expr(rel.clone().cast_as("oid").cast_as("bigint"))
            .expr(
                Func::cust("pg_catalog.has_table_privilege")
                    .arg(Func::cust("pg_catalog.current_user"))
                    .arg(rel)
                    .arg("SELECT"),
            )
            .from_subquery(input, "requested"),
    );
    let rows: Vec<(String, i64, bool)> = sqlx::query_as_with(sql, args).fetch_all(db).await?;
    let map = rows
        .into_iter()
        .map(|(name, oid, allowed)| (name, (oid, allowed)))
        .collect::<std::collections::BTreeMap<_, _>>();
    names
        .iter()
        .map(|name| map.get(*name).copied().ok_or(super::INVALID))
        .collect()
}
