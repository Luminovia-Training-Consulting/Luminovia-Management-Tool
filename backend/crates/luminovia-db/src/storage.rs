//! Private Unix-socket connections. No database URL, password in argv or pgpass fallback.
use sqlx::postgres::PgConnectOptions;
use std::{ffi::OsString, path::PathBuf};
pub fn options(
    config: [Option<OsString>; 4],
    invalid: &'static str,
) -> Result<PgConnectOptions, &'static str> {
    let [Some(socket), Some(database), Some(login), Some(file)] = config else {
        return Err(invalid);
    };
    let socket = PathBuf::from(socket);
    let file = PathBuf::from(file);
    let db = database.to_str().ok_or(invalid)?;
    let user = login.to_str().ok_or(invalid)?;
    if !socket.is_absolute()
        || !socket.is_dir()
        || !file.is_absolute()
        || !file.is_file()
        || [db, user].iter().any(|name| {
            name.is_empty()
                || name.len() > 63
                || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
    {
        return Err(invalid);
    }
    let metadata = file.metadata().map_err(|_| invalid)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(invalid);
        }
    }
    if metadata.len() > 4098 {
        return Err(invalid);
    }
    let pwd = std::fs::read_to_string(file).map_err(|_| invalid)?;
    let password = pwd.trim_end_matches(['\n', '\r']);
    if password.is_empty() || password.len() > 4096 || password.contains(['\n', '\r', '\0']) {
        return Err(invalid);
    }
    let options = PgConnectOptions::new_without_pgpass()
        .socket(socket)
        .port(5432)
        .username(user)
        .database(db)
        .password(password)
        .statement_cache_capacity(1024);
    Ok(options)
}

/// Send a transactional PostgreSQL `NOTIFY` via `pg_catalog.pg_notify`.
/// Call inside an open transaction so delivery occurs only after `COMMIT`.
pub async fn emit_pg_notify(
    conn: &mut sqlx::PgConnection,
    channel: &str,
    payload: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = crate::invoice_repository::builder::statement(
        sea_query::Query::select().expr(
            sea_query::Func::cust("pg_catalog.pg_notify")
                .arg(channel)
                .arg(payload),
        ),
    );
    sqlx::query_with(sql, args).execute(conn).await.map(|_| ())
}
