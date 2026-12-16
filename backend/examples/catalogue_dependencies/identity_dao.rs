//! Resolve each distinct address only once in the caller's catalogue snapshot.
use super::{Address, Result};
use luminovia_backend::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};

fn projection(batch: &[Address]) -> SelectStatement {
    // PostgreSQL zips set-returning projections. Derive all three arrays
    // together so a class, object and subobject always stay paired.
    let mut classes = Vec::with_capacity(batch.len());
    let mut objects = Vec::with_capacity(batch.len());
    let mut subs = Vec::with_capacity(batch.len());
    for &(class, object, sub) in batch {
        classes.push(class);
        objects.push(object);
        subs.push(sub);
    }
    let source = Query::select()
        .expr_as(
            Func::cust("pg_catalog.unnest").arg(Expr::val(classes).cast_as("bigint[]")),
            "class_id",
        )
        .expr_as(
            Func::cust("pg_catalog.unnest").arg(Expr::val(objects).cast_as("bigint[]")),
            "object_id",
        )
        .expr_as(
            Func::cust("pg_catalog.unnest").arg(Expr::val(subs).cast_as("integer[]")),
            "sub_id",
        )
        .take();
    let identity = Func::cust("pg_catalog.pg_identify_object")
        .arg(Expr::col("class_id").cast_as("oid"))
        .arg(Expr::col("object_id").cast_as("oid"))
        .arg(Expr::col("sub_id"));
    Query::select()
        .columns(["class_id", "object_id", "sub_id"])
        .expr_as(
            Expr::from(Func::cust("pg_catalog.to_json").arg(identity)).cast_as("text"),
            "identity",
        )
        .from_subquery(source, "addresses")
        .take()
}

fn parse(raw: &str) -> Result<Value> {
    let value: Value = serde_json::from_str(raw)?;
    let fields = value
        .as_object()
        .ok_or("expected catalogue identity object")?;
    if fields.len() != 4
        || !["type", "identity"].iter().all(|key| {
            fields
                .get(*key)
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty())
        })
        || !["schema", "name"]
            .iter()
            .all(|key| matches!(fields.get(*key), Some(Value::Null | Value::String(_))))
    {
        return Err("invalid catalogue identity fields".into());
    }
    Ok(value)
}

pub(super) async fn identify(
    conn: &mut PgConnection,
    addresses: &BTreeSet<Address>,
) -> Result<BTreeMap<Address, Value>> {
    let mut output = BTreeMap::new();
    let mut remaining = addresses.iter().copied();
    const BATCH: usize = 1024;
    let mut batch = Vec::with_capacity(BATCH);
    loop {
        batch.clear();
        batch.extend(remaining.by_ref().take(BATCH));
        if batch.is_empty() {
            break;
        }
        let (sql, args) = statement(&projection(&batch));
        for row in sqlx::query_with(sql, args).fetch_all(&mut *conn).await? {
            let key: Address = (row.try_get(0)?, row.try_get(1)?, row.try_get(2)?);
            if batch.binary_search(&key).is_err()
                || output.insert(key, parse(row.try_get(3)?)?).is_some()
            {
                return Err("unexpected or repeated catalogue identity".into());
            }
        }
    }
    if output.len() != addresses.len() {
        return Err("incomplete catalogue identity lookup".into());
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn binds_three_arrays_for_all_objects() {
        let (sql, _) = statement(&projection(&[(1259, 12345678, 0), (1259, 12345678, 2)]));
        assert_eq!(sql.0.matches("pg_catalog.unnest").count(), 3);
        assert!(
            sql.0
                .contains("pg_catalog.to_json(pg_catalog.pg_identify_object(")
        );
        assert!(sql.0.contains("$3") && !sql.0.contains("$4"));
        assert!(!sql.0.contains("12345678"));
    }
    #[test]
    fn accepts_nullable_names_but_requires_exact_identity_fields() {
        assert!(parse(r#"{"type":"function","schema":"public","name":null,"identity":"public.f(integer)"}"#).is_ok());
        assert!(
            parse(r#"{"type":"schema","schema":null,"name":"private","identity":"private"}"#)
                .is_ok()
        );
        assert!(parse(r#"{"type":"table","name":"courses","identity":"public.courses"}"#).is_err());
        assert!(
            parse(r#"{"type":"table","schema":"public","name":"courses","identity":null}"#)
                .is_err()
        );
        assert!(parse(r#"{"type":"table","schema":"public","name":"courses","identity":"public.courses","oid":42}"#).is_err());
    }
}
