//! Compare visible columns even when there are no rows. Resolve catalogue
//! identifiers by name under the caller's fixed pg_catalog search path.
use super::{Fingerprint, MAX_ITEMS, Result, Tables, digest};
use luminovia_backend::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, Order, Query};
use sqlx::{PgConnection, Row};

fn fingerprint(ordinal: usize, name: &str, attributes: [Option<&str>; 8]) -> Fingerprint {
    let position = (ordinal as u64).to_be_bytes();
    let mut fields = [None; 10];
    fields[0] = Some(position.as_slice());
    fields[1] = Some(name.as_bytes());
    fields[2..].copy_from_slice(&attributes.map(|a| a.map(str::as_bytes)));
    digest(&fields)
}

pub(super) async fn scan(conn: &mut PgConnection) -> Result<Tables> {
    let text = |column: &'static str| Expr::col(column).cast_as("text");
    let (sql, args) = statement(
        Query::select()
            .columns(["nspname", "relname", "attname"])
            .expr(Expr::col("atttypid").cast_as("regtype").cast_as("text"))
            .expr(text("atttypmod"))
            .expr(text("attndims"))
            .expr(text("attnotnull"))
            .expr(text("attidentity"))
            .expr(text("attgenerated"))
            .expr(
                Expr::col("attcollation")
                    .cast_as("regcollation")
                    .cast_as("text"),
            )
            .expr(
                Func::cust("pg_catalog.pg_get_expr")
                    .arg(Expr::col("adbin"))
                    .arg(Expr::col("adrelid")),
            )
            .from(("pg_catalog", "pg_class"))
            .inner_join(
                ("pg_catalog", "pg_namespace"),
                Expr::col(("pg_namespace", "oid")).equals(("pg_class", "relnamespace")),
            )
            .left_join(
                ("pg_catalog", "pg_attribute"),
                Expr::col("attrelid")
                    .equals(("pg_class", "oid"))
                    .and(Expr::col("attnum").gt(0))
                    .and(Expr::col("attisdropped").eq(false)),
            )
            .left_join(
                ("pg_catalog", "pg_attrdef"),
                Expr::col("adrelid")
                    .equals("attrelid")
                    .and(Expr::col("adnum").equals("attnum")),
            )
            .and_where(text("relkind").is_in(["r", "p"]))
            .order_by("attnum", Order::Asc),
    );
    let mut rows = sqlx::query_with(sql, args).fetch(conn);
    let mut tables = Tables::new();
    let mut count = 0;
    while let Some(next) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = next?;
        let schema: &str = row.try_get(0)?;
        if schema.starts_with("pg_") || schema == "information_schema" {
            continue;
        }
        count += 1;
        if count > MAX_ITEMS {
            return Err("too many catalogue columns".into());
        }
        let columns = tables
            .entry((schema.to_owned(), row.try_get(1)?))
            .or_default();
        // Preserve zero-column relations. Ignore physical holes left by
        // dropped columns, which are absent after a logical restore.
        if let Some(name) = row.try_get::<Option<&str>, _>(2)? {
            let mut attributes = [None; 8];
            for (index, field) in attributes.iter_mut().enumerate() {
                *field = row.try_get(index + 3)?;
            }
            columns.push(fingerprint(columns.len() + 1, name, attributes));
        }
    }
    for columns in tables.values_mut() {
        columns.sort_unstable();
    }
    Ok(tables)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changes_to_empty_table_columns_survive_digest_sorting() {
        let attributes = [
            Some("text"),
            Some("-1"),
            Some("0"),
            Some("false"),
            Some(""),
            Some(""),
            Some("default"),
            None,
        ];
        let first = fingerprint(1, "name", attributes);
        assert_ne!(first, fingerprint(2, "name", attributes));
        assert_ne!(first, fingerprint(1, "title", attributes));
        for index in 0..attributes.len() {
            let mut changed = attributes;
            changed[index] = Some("changed");
            assert_ne!(first, fingerprint(1, "name", changed));
        }
    }
}
