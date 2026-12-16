//! Transaction setup, role verification and restricted retention views.
//! LOCK TABLE NOWAIT requires fixed PostgreSQL syntax.
use super::{PgConnection, Result, TransactionProfile, refused};
use luminovia_backend::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, JoinType, LockBehavior, LockType, Order, Query};

fn setting(key: &'static str, value: &str) -> Expr {
    Func::cust("pg_catalog.set_config")
        .arg(key)
        .arg(value.to_owned())
        .arg(true)
        .into()
}
fn current(key: &'static str) -> Expr {
    Func::cust("pg_catalog.current_setting").arg(key).into()
}

async fn restricted(db: &mut PgConnection, login: &str) -> Result<bool> {
    let session = Expr::from(Func::cust("pg_catalog.session_user"));
    let membership = Query::select()
        .column("member")
        .from(("pg_catalog", "pg_auth_members"))
        .and_where(
            Expr::col("member")
                .equals(("r", "oid"))
                .or(Expr::col("roleid").equals(("r", "oid"))),
        )
        .to_owned();
    let schema = Query::select()
        .column(("n", "oid"))
        .from_as(("pg_catalog", "pg_namespace"), "n")
        .and_where(Expr::col(("n", "nspname")).cast_as("text").is_in([
            "private",
            "public",
            "maintenance",
            "portal_publication",
            "portal_alerts",
            "cron",
            "auth",
        ]))
        .and_where(Expr::from(
            Func::cust("pg_catalog.has_schema_privilege")
                .arg(Expr::col(("r", "oid")))
                .arg(Expr::col(("n", "oid")))
                .arg("CREATE"),
        ))
        .to_owned();
    let writes = Query::select()
        .column(("c", "oid"))
        .from_as(("pg_catalog", "pg_class"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_namespace"),
            "n",
            Expr::col(("n", "oid")).equals(("c", "relnamespace")),
        )
        .and_where(
            Expr::col(("n", "nspname"))
                .cast_as("text")
                .is_in(["private", "public", "auth", "cron"]),
        )
        .and_where(
            Expr::col(("c", "relkind"))
                .cast_as("text")
                .is_in(["r", "p"]),
        )
        .and_where(
            Expr::col(("c", "relowner"))
                .equals(("r", "oid"))
                .or(Expr::from(
                    Func::cust("pg_catalog.has_table_privilege")
                        .arg(Expr::col(("r", "oid")))
                        .arg(Expr::col(("c", "oid")))
                        .arg("DELETE,TRUNCATE"),
                ))
                .or(Expr::from(
                    Func::cust("pg_catalog.has_any_column_privilege")
                        .arg(Expr::col(("r", "oid")))
                        .arg(Expr::col(("c", "oid")))
                        .arg("UPDATE,INSERT"),
                )),
        )
        .to_owned();
    let mut role = Query::select();
    role.column("oid")
        .from_as(("pg_catalog", "pg_roles"), "r")
        .and_where(Expr::col("rolname").eq(session.clone()))
        .and_where(Expr::col("rolname").cast_as("text").eq(login.to_owned()))
        .and_where(Expr::from(Func::cust("pg_catalog.current_user")).eq(session))
        .and_where(current("role").eq("none"))
        .and_where(current("session_replication_role").eq("origin"))
        .and_where(Expr::col("rolcanlogin"))
        .and_where(Expr::not_exists(membership))
        .and_where(Expr::not_exists(schema))
        .and_where(Expr::not_exists(writes));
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
    let (s, a) = statement(Query::select().expr(Expr::exists(role)));
    sqlx::query_scalar_with(s, a).fetch_one(db).await
}
impl TransactionProfile {
    pub(super) async fn start<'a>(
        self,
        connection: &'a mut PgConnection,
        login: &str,
    ) -> Result<sqlx::Transaction<'a, sqlx::Postgres>> {
        use sqlx::Connection;
        let mut tx = connection
            .begin_with("begin isolation level read committed, read write")
            .await?;
        let db = &mut *tx;
        let (path, lock, timeout) = match self {
            Self::Retention => ("", "2s", "30s"),
            Self::Delivery => ("", "2s", "20s"),
            Self::AuthEvents => ("pg_catalog", "2s", "15s"),
            Self::Push => ("pg_catalog", "5s", "20s"),
        };
        let mut settings = Query::select();
        settings
            .expr(setting("search_path", path))
            .expr(setting("lock_timeout", lock))
            .expr(setting("statement_timeout", timeout))
            .expr(setting("idle_in_transaction_session_timeout", "10s"));
        if !matches!(self, Self::Push) {
            settings
                .expr(setting("timezone", "UTC"))
                .expr(setting("datestyle", "ISO, YMD"));
        }
        let (s, a) = statement(&settings);
        sqlx::query_with(s, a).execute(&mut *db).await?;
        if !restricted(db, login).await? {
            return Err(refused());
        }
        Ok(tx)
    }
}
pub(super) async fn begin(
    db: &mut PgConnection,
    installation: &str,
    job: &str,
) -> Result<(bool, Option<i64>)> {
    let (s, a) = statement(
        Query::select()
            .expr(setting("luminovia.maintenance_installation", installation))
            .expr(setting("luminovia.maintenance_job", job)),
    );
    sqlx::query_with(s, a).execute(&mut *db).await?;
    // Prevent legacy jobs being re-scheduled until this transaction ends.
    sqlx::query("lock table maintenance.legacy in share mode nowait")
        .execute(&mut *db)
        .await?;
    let cursor = Query::select()
        .column("last_slot")
        .from(("maintenance", "cursor"))
        .and_where(Expr::col("job").eq(job.to_owned()))
        .lock_with_behavior(LockType::Update, LockBehavior::SkipLocked)
        .to_owned();
    let (s, a) = statement(
        Query::select()
            .column("ready")
            .expr(Expr::from(cursor))
            .from(("maintenance", "identity")),
    );
    sqlx::query_as_with(s, a).fetch_one(db).await
}
pub(super) async fn mark(db: &mut PgConnection, job: &str, slot: i64) -> Result<()> {
    let (s, a) = statement(
        Query::update()
            .table(("maintenance", "cursor"))
            .value("last_slot", slot)
            .and_where(Expr::col("job").eq(job.to_owned())),
    );
    if sqlx::query_with(s, a).execute(db).await?.rows_affected() != 1 {
        return Err(refused());
    }
    Ok(())
}
pub(super) enum Batch {
    Activity,
    Plans,
    Permits,
    Attempts,
    Webhooks,
}
pub(super) async fn prune(db: &mut PgConnection, batch: Batch, before: String) -> Result<u64> {
    let (view, key, time, limit) = match batch {
        Batch::Activity => ("activity", "id", "created_at", 10000),
        Batch::Plans => ("plans", "id", "expires_at", 10000),
        Batch::Permits => ("permits", "id", "expires_at", 10000),
        Batch::Attempts => ("login_attempt", "identifier_hash", "window_start", 5000),
        Batch::Webhooks => ("webhook", "id", "occurred_at", 10000),
    };
    let table = ("maintenance", view);
    let at = Expr::val(before).cast_as("text").cast_as("timestamptz");
    let due = Query::select()
        .column(key)
        .from(table)
        .and_where(match batch {
            Batch::Attempts | Batch::Webhooks => Expr::col(time).lt(at),
            _ => Expr::col(time).lte(at),
        })
        .order_by(time, Order::Asc)
        .order_by(key, Order::Asc)
        .limit(limit)
        .lock_with_behavior(LockType::Update, LockBehavior::SkipLocked)
        .to_owned();
    let (s, a) = statement(
        Query::delete()
            .from_table(table)
            .and_where(Expr::col(key).in_subquery(due)),
    );
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected())
}
