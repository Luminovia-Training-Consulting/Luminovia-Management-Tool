//! The admission transaction requires PostgreSQL SET TRANSACTION and
//! SHARE ROW EXCLUSIVE locks. These grammar forms have no SeaQuery
//! representation. Only fixed statements are permitted here.
use super::{PgConnection, Result};
use luminovia_backend::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Func, LockType, Query};
use sqlx::postgres::PgRow;

pub(super) async fn configure(
    db: &mut PgConnection,
    read_only: bool,
    name: &str,
    user: &str,
) -> Result<()> {
    if read_only {
        sqlx::query("set transaction isolation level repeatable read, read only")
            .execute(&mut *db)
            .await?;
    }
    for sql in [
        "set local search_path=''",
        "set local time zone 'UTC'",
        "set local datestyle='ISO, YMD'",
        "set local lock_timeout='5s'",
        "set local statement_timeout='15s'",
        "set local idle_in_transaction_session_timeout='15s'",
        "set local row_security=off",
    ] {
        sqlx::query(sql).execute(&mut *db).await?;
    }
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
    Ok(())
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
    sqlx::query("lock table auth.users,public.profiles,public.organisations,public.course_runs,public.jobs,public.contracts,public.invoices,public.documents,public.messages in share row exclusive mode").execute(db).await?;
    Ok(())
}
pub(super) async fn lock_users(db: &mut PgConnection) -> Result<()> {
    sqlx::query(
        "lock table auth.users,public.profiles,public.user_roles in share row exclusive mode",
    )
    .execute(db)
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
