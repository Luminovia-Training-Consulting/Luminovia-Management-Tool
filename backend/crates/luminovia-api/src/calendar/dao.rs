//! Dedicated capability reader using a repeatable, read-only snapshot.
use super::wire;
use luminovia_db::invoice_repository::builder::{statement, text};
use luminovia_db::transaction_dao::Profile as TxProfile;
use sea_query::{Expr, ExprTrait, Func, Query, UnionType};
use sqlx::{PgConnection, PgPool, Postgres, Result, Transaction};

fn session() -> Expr {
    Func::cust("pg_catalog.session_user").into()
}

pub(super) async fn safe_login(db: &mut PgConnection) -> Result<bool> {
    let membership = Query::select()
        .column("member")
        .from(("pg_catalog", "pg_auth_members"))
        .and_where(Expr::col("member").equals(("r", "oid")))
        .to_owned();
    let mut role = Query::select();
    role.column("oid")
        .from_as(("pg_catalog", "pg_roles"), "r")
        .and_where(Expr::col("rolname").eq(session()))
        .and_where(Expr::from(Func::cust("pg_catalog.current_user")).eq(session()))
        .and_where(Expr::col("rolcanlogin"))
        .and_where(Expr::not_exists(membership));
    for field in [
        "rolsuper",
        "rolinherit",
        "rolcreatedb",
        "rolcreaterole",
        "rolreplication",
        "rolbypassrls",
    ] {
        role.and_where(Expr::col(field).not());
    }
    for (relation, allowed) in [
        ("private.feed_label", true),
        ("private.feed_teaching", true),
        ("private.feed_personal", true),
        ("private.calendar_subscriptions", false),
        ("private.feed_authorization", false),
        ("public.personal_events", false),
    ] {
        role.and_where(
            Expr::from(
                Func::cust("pg_catalog.has_table_privilege")
                    .arg(relation)
                    .arg("SELECT"),
            )
            .eq(allowed),
        );
    }
    let (s, a) = statement(Query::select().expr(Expr::exists(role)));
    sqlx::query_scalar_with(s, a).fetch_one(db).await
}

pub(super) async fn begin(pool: &PgPool, hash: &str) -> Result<Transaction<'static, Postgres>> {
    let acquire_start = std::time::Instant::now();
    let mut tx = TxProfile::Snapshot.pool(pool).await?;
    let acquire_wait_ms = u64::try_from(acquire_start.elapsed().as_millis()).unwrap_or(u64::MAX);
    if acquire_wait_ms >= 100 {
        tracing::warn!(
            target: "luminovia_api::calendar_db",
            event = "db_pool_slow_acquire",
            acquire_wait_ms,
            "slow calendar DB pool acquire"
        );
    }
    let mut q = Query::select();
    for (key, value) in [
        ("timezone", "UTC"),
        ("datestyle", "ISO, YMD"),
        ("statement_timeout", "3500ms"),
        ("lock_timeout", "2000ms"),
        ("idle_in_transaction_session_timeout", "15000ms"),
        ("search_path", "pg_catalog"),
        ("luminovia.calendar_hash", hash),
    ] {
        q.expr(
            Func::cust("pg_catalog.set_config")
                .arg(key)
                .arg(value.to_owned())
                .arg(true),
        );
    }
    let (s, a) = statement(&q);
    sqlx::query_with(s, a).execute(&mut *tx).await?;
    Ok(tx)
}
pub(super) async fn label(db: &mut PgConnection) -> Result<(String, String)> {
    let (s, a) = statement(
        Query::select()
            .column("label")
            .expr(Expr::from(Func::cust("pg_catalog.transaction_timestamp")).cast_as("text"))
            .from(("private", "feed_label")),
    );
    sqlx::query_as_with(s, a).fetch_one(db).await
}
pub(super) async fn entries(
    db: &mut PgConnection,
    from: jiff::Timestamp,
    to: jiff::Timestamp,
) -> Result<Vec<wire::FeedRow>> {
    let stamp = |v: jiff::Timestamp| {
        Expr::val(v.to_string())
            .cast_as("text")
            .cast_as("timestamptz")
    };
    let feed = |table: &'static str, personal: bool| {
        Query::select()
            .expr(text("id"))
            .column("title")
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .column("time_zone")
            .expr(Expr::val(personal))
            .from(("private", table))
            .and_where(Expr::col("ends_at").gt(stamp(from)))
            .and_where(Expr::col("starts_at").lt(stamp(to)))
            .to_owned()
    };
    let (s, a) = statement(
        feed("feed_teaching", false)
            .union(UnionType::All, feed("feed_personal", true))
            .limit(wire::MAX_ITEMS as u64 + 1),
    );
    sqlx::query_as_with(s, a).fetch_all(db).await
}
#[cfg(test)]
pub(super) async fn identity(pool: &PgPool) -> Result<(String, String)> {
    let (s, a) = statement(
        Query::select()
            .expr(Expr::from(Func::cust("pg_catalog.current_database")).cast_as("text"))
            .expr(session().cast_as("text")),
    );
    sqlx::query_as_with(s, a).fetch_one(pool).await
}
#[cfg(test)]
pub(super) async fn probe_base_table(pool: &PgPool) -> Result<()> {
    let (s, a) = statement(
        Query::select()
            .column("id")
            .from(("public", "personal_events"))
            .limit(1),
    );
    sqlx::query_with(s, a).fetch_optional(pool).await?;
    Ok(())
}
