//! Compare portable catalogue identities, not installation-specific OIDs.
//! Definitions and grant strings never leave the fingerprinting pass.
use super::{Fingerprint, MAX_ITEMS, Result, Tables, digest};
use luminovia_backend::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};
use sqlx::{PgConnection, Row};

fn routines() -> SelectStatement {
    let oid = Expr::col(("pg_proc", "oid"));
    Query::select()
        .columns(["nspname", "proname"])
        .expr(Func::cust("pg_catalog.pg_get_function_identity_arguments").arg(oid.clone()))
        .expr(text("prokind"))
        .expr(Func::cust("pg_catalog.pg_get_userbyid").arg(Expr::col("proowner")))
        // Aggregate definitions are not functions. Keep the aggregate identity,
        // owner and grants without calling the unsupported deparser.
        .expr(
            Expr::case(text("prokind").eq("a"), Expr::null())
                .finally(Func::cust("pg_catalog.pg_get_functiondef").arg(oid)),
        )
        .expr(
            Expr::from(Func::cust("pg_catalog.array_to_json").arg(Expr::col("proacl")))
                .cast_as("text"),
        )
        .from(("pg_catalog", "pg_proc"))
        .inner_join(
            ("pg_catalog", "pg_namespace"),
            Expr::col(("pg_namespace", "oid")).equals(("pg_proc", "pronamespace")),
        )
        .take()
}

fn triggers() -> SelectStatement {
    Query::select()
        .columns(["nspname", "relname", "tgname"])
        // ENABLE REPLICA / ALWAYS / DISABLE are absent from pg_get_triggerdef.
        .expr(text("tgenabled"))
        .expr(Func::cust("pg_catalog.pg_get_triggerdef").arg(Expr::col(("pg_trigger", "oid"))))
        .from(("pg_catalog", "pg_trigger"))
        .inner_join(
            ("pg_catalog", "pg_class"),
            Expr::col(("pg_class", "oid")).equals(("pg_trigger", "tgrelid")),
        )
        .inner_join(
            ("pg_catalog", "pg_namespace"),
            Expr::col(("pg_namespace", "oid")).equals(("pg_class", "relnamespace")),
        )
        .and_where(Expr::col("tgisinternal").not())
        .take()
}

fn routine_digest(fields: [Option<&[u8]>; 5], mut grants: Option<Vec<String>>) -> Fingerprint {
    let mut parts = fields.to_vec();
    // Distinguish default privileges (NULL) from an explicitly empty ACL.
    if let Some(items) = &mut grants {
        items.sort_unstable();
        parts.extend(items.iter().map(|item| Some(item.as_bytes())));
    } else {
        parts.push(None);
    }
    digest(&parts)
}

pub(super) async fn scan(conn: &mut PgConnection) -> Result<Tables> {
    let mut result = Tables::new();
    let mut count = 0;
    for (category, mut query) in [("routines", routines()), ("triggers", triggers())] {
        let (sql, args) = statement(
            query
                .and_where(text("nspname").not_like(r"pg\_%"))
                .and_where(text("nspname").ne("information_schema")),
        );
        let mut rows = sqlx::query_with(sql, args).fetch(&mut *conn);
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            let row = row?;
            count += 1;
            if count > MAX_ITEMS {
                return Err("too many routines or triggers".into());
            }
            let schema: String = row.try_get(0)?;
            let bytes = |i: usize| row.try_get::<&str, _>(i).map(|s| Some(s.as_bytes()));
            let hash = if category == "routines" {
                let definition = row.try_get::<Option<&str>, _>(5)?.map(str::as_bytes);
                routine_digest(
                    [bytes(1)?, bytes(2)?, bytes(3)?, bytes(4)?, definition],
                    row.try_get::<Option<&str>, _>(6)?
                        .map(serde_json::from_str)
                        .transpose()?,
                )
            } else {
                digest(&[bytes(1)?, bytes(2)?, bytes(3)?, bytes(4)?])
            };
            result
                .entry((schema, category.to_owned()))
                .or_default()
                .push(hash);
        }
    }
    for hashes in result.values_mut() {
        hashes.sort_unstable();
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn acl_order_is_irrelevant_but_default_grants_and_overloads_are_distinct() {
        let hash = |identity: &str, grants| {
            routine_digest(
                [
                    Some(b"lookup"),
                    Some(identity.as_bytes()),
                    Some(b"f"),
                    Some(b"owner"),
                    Some(b"body"),
                ],
                grants,
            )
        };
        let grants = vec![String::from("a=X/owner"), String::from("b=X/owner")];
        let first = hash("text", Some(grants.clone()));
        assert_eq!(
            first,
            hash("text", Some(grants.into_iter().rev().collect()))
        );
        assert_ne!(first, hash("text", Some(vec!["a=X/owner".into()])));
        assert_ne!(hash("text", None), hash("text", Some(vec![])));
        assert_ne!(hash("text", None), hash("uuid", None));
    }
}
