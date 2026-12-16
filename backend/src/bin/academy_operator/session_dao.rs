//! The admission transaction uses SQLx transaction options and
//! SHARE ROW EXCLUSIVE locks. These grammar forms have no SeaQuery
//! representation. Only fixed statements are permitted here.
use super::{PgConnection, Result};
use luminovia_backend::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Func, LockType, Query};
use sqlx::postgres::PgRow;

pub(super) async fn begin<'a>(
    connection: &'a mut PgConnection,
    read_only: bool,
    name: &str,
    user: &str,
) -> Result<sqlx::Transaction<'a, sqlx::Postgres>> {
    use sqlx::Connection;
    let mut tx = if read_only {
        connection.begin_with("begin isolation level repeatable read, read only").await?
    } else {
        // A writer may wait for another transaction during admission. The
        // subsequent checks must see commits made while it waited.
        connection
            .begin_with("begin isolation level read committed, read write")
            .await?
    };
    let db = &mut *tx;
    // Configure the transaction locally in one round trip. Keep admission in a
    // separate statement to guarantee it runs with the selected search path.
    let mut settings = Query::select();
    for (key, value) in [
        ("search_path", ""),
        ("TimeZone", "UTC"),
        ("DateStyle", "ISO, YMD"),
        ("lock_timeout", "5s"),
        ("statement_timeout", "15s"),
        ("idle_in_transaction_session_timeout", "15s"),
        ("row_security", "off"),
    ] {
        settings.expr(
            Func::cust("pg_catalog.set_config")
                .arg(key)
                .arg(value)
                .arg(true),
        );
    }
    let (sql, args) = statement(&settings);
    sqlx::query_with(sql, args).execute(&mut *db).await?;
    let login = Expr::from(Func::cust("pg_catalog.session_user"));
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::val(true))
            .and_where(
                Expr::from(Func::cust("pg_catalog.current_database"))
                    .cast_as("text")
                    .eq(name.to_owned()),
            )
            .and_where(login.clone().cast_as("text").eq(user.to_owned()))
            .and_where(Expr::from(Func::cust("pg_catalog.current_user")).eq(login))
            .and_where(Expr::from(Func::cust("pg_catalog.inet_server_addr")).is_null())
            .and_where(
                Expr::from(
                    Func::cust("pg_catalog.current_setting").arg("session_replication_role"),
                )
                .eq("origin"),
            ),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or("target")?;
    Ok(tx)
}
pub(super) async fn identity(db: &mut PgConnection) -> Result<PgRow> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("installation_id"), "installation_id")
            .column("edition")
            .from(("private", "installation_identity"))
            .and_where(Expr::col("singleton"))
            .lock(LockType::Update),
    );
    Ok(sqlx::query_with(sql, args).fetch_one(db).await?)
}
pub(super) async fn lock_installation(db: &mut PgConnection) -> Result<()> {
    luminovia_backend::transaction_dao::Operation::AcademyInstallation
        .apply(db)
        .await?;
    Ok(())
}
pub(super) async fn lock_users(db: &mut PgConnection) -> Result<()> {
    luminovia_backend::transaction_dao::Operation::AcademyUsers
        .apply(db)
        .await?;
    Ok(())
}

// SeaQuery does not expose a PostgreSQL array-subscript expression.
// Read index 1 exactly, even for migration ledgers with other array bounds.
// Streaming only this element avoids loading every statement of a baseline.
pub(super) fn inventory(
    db: &mut PgConnection,
) -> futures_core::stream::BoxStream<'_, std::result::Result<PgRow, sqlx::Error>> {
    sqlx::query("select version,statements[1] as source from supabase_migrations.schema_migrations order by version").fetch(db)
}
