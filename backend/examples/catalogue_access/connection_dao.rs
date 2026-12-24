//! A local catalogue snapshot must be read-only and use stable object names.
use sqlx::{Connection, PgConnection, postgres::PgConnectOptions};
use std::path::Path;
pub(super) async fn open(
    socket: &Path,
    database: &str,
    name: &'static str,
) -> super::Result<PgConnection> {
    let options = PgConnectOptions::new()
        .socket(socket)
        .database(database)
        .application_name(name)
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
    PgConnection::connect_with(&options)
        .await
        .map_err(Into::into)
}
