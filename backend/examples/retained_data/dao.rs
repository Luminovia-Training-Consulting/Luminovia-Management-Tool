//! Only catalogue identifiers are used as quoted table names. No network URL,
//! SQL expression or selection filter is accepted from the operator.
use super::{MAX_ITEMS, Result, Tables, field};
use luminovia_backend::invoice_repository::builder::statement;
use sea_query::{Asterisk, Query};
use sha2::{Digest, Sha256};
use sqlx::{Column, Connection, PgConnection, Row, TypeInfo, ValueRef, postgres::PgConnectOptions};
use std::path::Path;
pub(super) async fn scan(socket: &Path, database: &str) -> Result<Tables> {
    let options = PgConnectOptions::new()
        .socket(socket)
        .database(database)
        .application_name("luminovia-retained-data")
        .options([
            ("row_security", "off"),
            ("search_path", "pg_catalog"),
            ("lock_timeout", "3s"),
            ("statement_timeout", "5min"),
        ]);
    let mut conn = PgConnection::connect_with(&options).await?;
    let mut tx = conn
        .begin_with("begin isolation level repeatable read, read only")
        .await?;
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
    Ok(tables)
}
