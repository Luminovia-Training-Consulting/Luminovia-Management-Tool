//! Only catalogue identifiers are used as quoted table names. No network URL,
//! SQL expression or selection filter is accepted from the operator.
use super::{MAX_ITEMS, Result, Tables, field};
use luminovia_backend::invoice_repository::builder::statement;
use sea_query::{Asterisk, Query};
use sha2::{Digest, Sha256};
use sqlx::{Column, Connection, PgConnection, Row, TypeInfo, ValueRef, postgres::PgConnectOptions};
use std::path::Path;
pub(super) async fn scan(socket: &Path, database: &str) -> Result<super::Snapshot> {
    let options = PgConnectOptions::new()
        .socket(socket)
        .database(database)
        .application_name("luminovia-retained-data")
        .options([
            ("row_security", "off"),
            ("default_transaction_read_only", "on"),
            ("default_transaction_isolation", "repeatable read"),
            ("timezone", "UTC"),
            ("search_path", "pg_catalog"),
            ("lock_timeout", "3s"),
            ("statement_timeout", "5min"),
        ]);
    let mut conn = PgConnection::connect_with(&options).await?;
    let mut tx = conn.begin().await?;
    let (sql, args) = statement(
        Query::select()
            .columns(["schemaname", "tablename"])
            .from(("pg_catalog", "pg_tables")),
    );
    let list = sqlx::query_with(sql, args).fetch_all(&mut *tx).await?;
    let mut tables = Tables::new();
    let mut total = 0;
    for entry in list {
        let schema: String = entry.try_get(0)?;
        if schema.starts_with("pg_") || schema == "information_schema" {
            continue;
        }
        let table: String = entry.try_get(1)?;
        let (sql, args) = statement(
            Query::select()
                .column(Asterisk)
                .from((schema.clone(), table.clone())),
        );
        let mut stream = sqlx::query_with(sql, args)
            .persistent(false)
            .fetch(&mut *tx);
        let mut fingerprints = vec![];
        while let Some(next) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
            total += 1;
            if total > MAX_ITEMS {
                return Err("too many rows".into());
            }
            let row = next?;
            let mut hash = Sha256::new();
            for column in row.columns() {
                field(&mut hash, Some(column.name().as_bytes()));
                field(&mut hash, Some(column.type_info().name().as_bytes()));
                let value = row.try_get_raw(column.ordinal())?;
                if value.is_null() {
                    field(&mut hash, None);
                } else {
                    field(
                        &mut hash,
                        Some(value.as_bytes().map_err(|_| "invalid column")?),
                    );
                }
            }
            fingerprints.push(hash.finalize().into());
        }
        fingerprints.sort_unstable();
        tables.insert((schema, table), fingerprints);
    }
    let metadata = [
        ("schemas", schemas(&mut tx).await?),
        ("columns", super::columns::scan(&mut tx).await?),
        ("sequences", super::sequences::scan(&mut tx).await?),
        ("roles", super::roles::scan(&mut tx).await?),
        ("policies", super::policies::scan(&mut tx).await?),
        ("routines", super::routines::scan(&mut tx).await?),
    ];
    tx.rollback().await?;
    for (schema, table) in [
        ("auth", "users"),
        ("storage", "objects"),
        ("public", "profiles"),
        ("public", "jobs"),
        ("public", "job_claims"),
        ("public", "invoices"),
    ] {
        if !tables.contains_key(&(schema.to_owned(), table.to_owned())) {
            return Err("missing required table".into());
        }
    }
    Ok(super::Snapshot {
        rows: tables,
        metadata,
    })
}

async fn schemas(conn: &mut PgConnection) -> Result<Tables> {
    use sea_query::{Expr, ExprTrait, Func};
    let (sql, args) = statement(
        Query::select()
            .column("nspname")
            .expr(Func::cust("pg_catalog.pg_get_userbyid").arg(Expr::col("nspowner")))
            .expr(Expr::col("nspacl").cast_as("text[]"))
            .from(("pg_catalog", "pg_namespace")),
    );
    let mut tables = Tables::new();
    for row in sqlx::query_with(sql, args).fetch_all(conn).await? {
        let name: String = row.try_get(0)?;
        if name.starts_with("pg_") || name == "information_schema" {
            continue;
        }
        let owner: String = row.try_get(1)?;
        let acl: Option<Vec<String>> = row.try_get(2)?;
        let mut hashes = vec![super::digest(&[
            Some(b"owner"),
            Some(owner.as_bytes()),
            Some(&[u8::from(acl.is_some())]),
        ])];
        if let Some(grants) = acl {
            hashes.extend(
                grants
                    .iter()
                    .map(|g| super::digest(&[Some(b"grant"), Some(g.as_bytes())])),
            );
        }
        hashes.sort_unstable();
        tables.insert((name, "schema".into()), hashes);
    }
    Ok(tables)
}
