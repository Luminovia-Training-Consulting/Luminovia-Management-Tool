//! Resolve and verify the full graph in two bound reads around one LOCK.
//! The caller supplies validated catalogue names in deterministic order.
use super::{BTreeSet, DENIED, INVALID, PgConnection, Result};
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, Query, extension::postgres::PgFunc};

fn lock_command(ids: &[i64]) -> Result<sqlx::AssertSqlSafe<String>> {
    // PostgreSQL LOCK requires identifiers and SeaQuery has no LOCK TABLE
    // statement. Only canonical positive 32-bit catalogue OIDs enter the text.
    let mut sql = String::from("lock table ");
    for (index, id) in ids.iter().enumerate() {
        let oid = u32::try_from(*id).ok().filter(|n| *n != 0).ok_or(INVALID)?;
        if index > 0 {
            sql.push(',');
        }
        sql.push_str("private.deletion_lock_");
        sql.push_str(&oid.to_string());
    }
    if ids.is_empty() {
        return Err(INVALID);
    }
    sql.push_str(" in share row exclusive mode");
    Ok(sqlx::AssertSqlSafe(sql))
}

pub(super) async fn acquire(db: &mut PgConnection, names: Vec<String>) -> Result<()> {
    if names.is_empty() {
        return Ok(());
    }
    let count = names.len();
    let keys = Query::select()
        .expr_as(
            Func::cust("pg_catalog.unnest").arg(Expr::val(names).cast_as("text[]")),
            "name",
        )
        .take();
    let (sql, args) = statement(
        Query::select()
            .column("name")
            .expr(
                Expr::col("name")
                    .cast_as("regclass")
                    .cast_as("oid")
                    .cast_as("bigint"),
            )
            .from_subquery(keys, "requested"),
    );
    let mut found: Vec<(String, i64)> = sqlx::query_as_with(sql, args).fetch_all(&mut *db).await?;
    if found.len() != count {
        return Err(INVALID);
    }
    // Preserve the same bytewise lock ordering across all deletion workers.
    found.sort_unstable();
    let ids: Vec<i64> = found.into_iter().map(|(_, oid)| oid).collect();
    sqlx::query(lock_command(&ids)?)
        .persistent(false)
        .execute(&mut *db)
        .await?;
    let relation = Expr::col("relation").cast_as("bigint");
    let (sql, args) = statement(
        Query::select()
            .expr(relation.clone())
            .from(("pg_catalog", "pg_locks"))
            .and_where(Expr::col("pid").eq(Func::cust("pg_catalog.pg_backend_pid")))
            .and_where(Expr::col("locktype").eq("relation"))
            .and_where(Expr::col("granted"))
            .and_where(relation.eq(PgFunc::any(Expr::val(ids.clone()).cast_as("bigint[]"))))
            .and_where(Expr::col("mode").is_in([
                "ShareRowExclusiveLock",
                "ExclusiveLock",
                "AccessExclusiveLock",
            ])),
    );
    let locked: Vec<i64> = sqlx::query_scalar_with(sql, args).fetch_all(db).await?;
    let held: BTreeSet<_> = locked.into_iter().collect();
    if !ids.iter().all(|id| held.contains(id)) {
        return Err(DENIED);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locks_only_nonzero_catalogue_ids_and_keeps_order() {
        for ids in [vec![], vec![0], vec![-1], vec![1, i64::from(u32::MAX) + 1]] {
            assert!(lock_command(&ids).is_err());
        }
        assert_eq!(
            lock_command(&[90, 1]).unwrap().0,
            "lock table private.deletion_lock_90,private.deletion_lock_1 in share row exclusive mode"
        );
    }
}
