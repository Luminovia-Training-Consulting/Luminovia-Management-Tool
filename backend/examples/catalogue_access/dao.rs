use super::{Catalogue, Grants, KINDS, ROLES, Result, SCHEMAS};
use luminovia_backend::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};
use sqlx::{
    Connection, PgConnection, Row,
    postgres::{PgConnectOptions, PgRow},
};
use std::path::Path;

// Built-in ACL evaluators account for ownership, PUBLIC and inherited grants.
// Avoid scanning ACL strings and avoid making a round trip for each routine.
fn add_grants(
    query: &mut SelectStatement,
    data: &Catalogue,
    table: &'static str,
    function: &'static str,
    permission: &'static str,
) {
    for (i, role) in ROLES.into_iter().enumerate() {
        if data.roles[i].is_some() {
            query.expr(
                Func::cust(function)
                    .arg(Expr::val(role).cast_as("name"))
                    .arg(Expr::col((table, "oid")))
                    .arg(permission),
            );
        }
    }
}
fn grants(data: &Catalogue, row: &PgRow, mut column: usize) -> Result<Grants> {
    let mut values = [None; 3];
    for (slot, attrs) in values.iter_mut().zip(data.roles) {
        if attrs.is_some() {
            *slot = Some(row.try_get(column)?);
            column += 1;
        }
    }
    Ok(values)
}
pub(super) async fn scan(socket: &Path, database: &str) -> Result<Catalogue> {
    let options = PgConnectOptions::new()
        .socket(socket)
        .database(database)
        .application_name("luminovia-catalogue-access")
        .options([
            ("search_path", "pg_catalog"),
            ("TimeZone", "UTC"),
            ("DateStyle", "ISO,YMD"),
            ("IntervalStyle", "postgres"),
            ("quote_all_identifiers", "off"),
            ("statement_timeout", "30s"),
            ("default_transaction_read_only", "on"),
            ("default_transaction_isolation", "serializable"),
        ]);
    let mut conn = PgConnection::connect_with(&options).await?;
    let mut tx = conn.begin().await?;
    let mut data = Catalogue::default();
    let (sql, args) = statement(
        Query::select()
            .columns(["rolname", "rolcanlogin", "rolbypassrls"])
            .from(("pg_catalog", "pg_roles"))
            .and_where(Expr::col("rolname").is_in(ROLES)),
    );
    for row in sqlx::query_with(sql, args).fetch_all(&mut *tx).await? {
        let role: String = row.try_get(0)?;
        let i = ROLES
            .iter()
            .position(|name| *name == role)
            .ok_or("unexpected role")?;
        data.roles[i] = Some((row.try_get(1)?, row.try_get(2)?));
    }
    let mut schemas = Query::select();
    schemas
        .column("nspname")
        .from(("pg_catalog", "pg_namespace"))
        .and_where(Expr::col("nspname").is_in(SCHEMAS));
    add_grants(
        &mut schemas,
        &data,
        "pg_namespace",
        "pg_catalog.has_schema_privilege",
        "USAGE",
    );
    let (sql, args) = statement(&schemas);
    for row in sqlx::query_with(sql, args).fetch_all(&mut *tx).await? {
        data.schemas
            .push((row.try_get(0)?, grants(&data, &row, 1)?));
    }
    let mut routines = Query::select();
    routines
        .columns(["nspname", "proname"])
        .expr(
            Func::cust("pg_catalog.pg_get_function_identity_arguments")
                .arg(Expr::col(("pg_proc", "oid"))),
        )
        .expr(Expr::col("prokind").cast_as("text"))
        .column("prosecdef")
        .from(("pg_catalog", "pg_proc"))
        .inner_join(
            ("pg_catalog", "pg_namespace"),
            Expr::col(("pg_namespace", "oid")).equals(("pg_proc", "pronamespace")),
        )
        .and_where(Expr::col("nspname").is_in(SCHEMAS))
        .and_where(Expr::col("prokind").cast_as("text").is_in(KINDS));
    add_grants(
        &mut routines,
        &data,
        "pg_proc",
        "pg_catalog.has_function_privilege",
        "EXECUTE",
    );
    let (sql, args) = statement(&routines);
    for row in sqlx::query_with(sql, args).fetch_all(&mut *tx).await? {
        data.routines.push((
            row.try_get(0)?,
            row.try_get(1)?,
            row.try_get(2)?,
            row.try_get(3)?,
            row.try_get(4)?,
            grants(&data, &row, 5)?,
        ));
    }
    tx.rollback().await?;
    Ok(data)
}
