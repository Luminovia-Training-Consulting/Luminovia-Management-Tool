//! Resolve and verify the full graph in two bound reads around one LOCK.
//! The caller supplies validated catalogue names in deterministic order.
use super::{DENIED, INVALID, PgConnection, Result};
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, Query, extension::postgres::PgFunc};
use std::fmt::Write;

fn lock_command(ids: &[i64]) -> Result<sqlx::AssertSqlSafe<String>> {
    // PostgreSQL LOCK requires identifiers and SeaQuery has no LOCK TABLE
    // statement. Only canonical positive 32-bit catalogue OIDs enter the text.
    if ids.is_empty() {
        return Err(INVALID);
    }
    const PREFIX: &str = "lock table ";
    const TABLE: &str = "private.deletion_lock_";
    const MODE: &str = " in share row exclusive mode";
    // One comma and at most ten decimal digits per catalogue OID.
    let mut sql = String::with_capacity(PREFIX.len() + MODE.len() + ids.len() * (TABLE.len() + 11));
    sql.push_str(PREFIX);
    for (index, id) in ids.iter().enumerate() {
        let oid = u32::try_from(*id).ok().filter(|n| *n != 0).ok_or(INVALID)?;
        if index > 0 {
            sql.push(',');
        }
        write!(&mut sql, "{TABLE}{oid}").map_err(|_| INVALID)?;
    }
    sql.push_str(MODE);
    Ok(sqlx::AssertSqlSafe(sql))
}

// A relation can be renamed while waiting for its lock. Check the original
// name/OID pairs, not just the set of held OIDs. A single backend can hold
// multiple qualifying modes on the same relation.
fn verify(mut held: Vec<(String, i64)>, requested: &[(String, i64)]) -> Result<()> {
    held.sort_unstable();
    held.dedup();
    if held != requested {
        return Err(DENIED);
    }
    Ok(())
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
    let ids: Vec<i64> = found.iter().map(|(_, oid)| *oid).collect();
    sqlx::query(lock_command(&ids)?)
        .persistent(false)
        .execute(&mut *db)
        .await?;
    let relation = Expr::col("relation").cast_as("bigint");
    let (sql, args) = statement(
        Query::select()
            .expr(relation.clone())
            .columns(["nspname", "relname"])
            .from(("pg_catalog", "pg_locks"))
            .inner_join(
                ("pg_catalog", "pg_class"),
                Expr::col(("pg_class", "oid")).equals(("pg_locks", "relation")),
            )
            .inner_join(
                ("pg_catalog", "pg_namespace"),
                Expr::col(("pg_namespace", "oid")).equals(("pg_class", "relnamespace")),
            )
            .and_where(Expr::col("pid").eq(Func::cust("pg_catalog.pg_backend_pid")))
            .and_where(Expr::col("locktype").eq("relation"))
            .and_where(Expr::col("granted"))
            .and_where(relation.eq(PgFunc::any(Expr::val(ids).cast_as("bigint[]"))))
            .and_where(Expr::col("mode").is_in([
                "ShareRowExclusiveLock",
                "ExclusiveLock",
                "AccessExclusiveLock",
            ])),
    );
    let locked: Vec<(i64, String, String)> = sqlx::query_as_with(sql, args).fetch_all(db).await?;
    let held = locked
        .into_iter()
        .map(|(oid, schema, name)| (format!("{schema}.{name}"), oid))
        .collect();
    verify(held, &found)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn held_relations_must_still_match_every_original_address() {
        let a = ("private.courses".to_owned(), 25);
        let b = ("public.courses".to_owned(), 7);
        let expected = [a.clone(), b.clone()];
        assert!(verify(vec![b.clone(), a.clone(), b.clone()], &expected).is_ok());
        assert!(verify(vec![a.clone(), a.clone()], &expected).is_err());
        assert!(verify(vec![(a.0.clone(), b.1), (b.0.clone(), a.1)], &expected).is_err());
        assert!(
            verify(
                vec![a.clone(), ("public.renamed".to_owned(), b.1)],
                &expected
            )
            .is_err()
        );
    }

    #[test]
    fn locks_only_nonzero_catalogue_ids_and_keeps_order() {
        for ids in [vec![], vec![0], vec![-1], vec![1, i64::from(u32::MAX) + 1]] {
            assert!(lock_command(&ids).is_err());
        }
        assert!(
            lock_command(&[i64::from(u32::MAX)])
                .unwrap()
                .0
                .contains("deletion_lock_4294967295 ")
        );
        assert_eq!(
            lock_command(&[90, 1]).unwrap().0,
            "lock table private.deletion_lock_90,private.deletion_lock_1 in share row exclusive mode"
        );
    }
}
