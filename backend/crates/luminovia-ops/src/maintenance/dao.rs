//! Transaction setup, role verification and restricted retention views.
//! LOCK TABLE NOWAIT requires fixed PostgreSQL syntax.
use super::{PgConnection, Result, TransactionProfile, refused};
use luminovia_db::invoice_repository::builder::statement;
use luminovia_db::transaction_dao::Profile as TxProfile;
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
        let mut tx = TxProfile::Fresh.connection(connection).await?;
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
    luminovia_db::transaction_dao::Operation::Maintenance
        .apply(db)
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
#[derive(Clone, Copy)]
pub(super) enum Batch {
    Activity,
    Plans,
    Permits,
    Attempts,
    Webhooks,
}

struct PruneSpec {
    view: &'static str,
    key: &'static str,
    time: &'static str,
    strict_lt: bool,
    batch_size: u64,
    max_batches: usize,
    max_rows: u64,
    max_wall_time: std::time::Duration,
}

const CATCHUP_MAX_BATCHES: usize = 6;
// Three administration views run sequentially inside one 50s job timeout, so
// capping each call at 12s leaves headroom for commit and cursor updates.
const CATCHUP_MAX_WALL_TIME: std::time::Duration = std::time::Duration::from_secs(12);

impl Batch {
    fn spec(self) -> PruneSpec {
        match self {
            Self::Activity => PruneSpec {
                view: "activity",
                key: "id",
                time: "created_at",
                strict_lt: false,
                batch_size: 5_000,
                max_batches: CATCHUP_MAX_BATCHES,
                max_rows: 30_000,
                max_wall_time: CATCHUP_MAX_WALL_TIME,
            },
            Self::Plans => PruneSpec {
                view: "plans",
                key: "id",
                time: "expires_at",
                strict_lt: false,
                batch_size: 5_000,
                max_batches: CATCHUP_MAX_BATCHES,
                max_rows: 30_000,
                max_wall_time: CATCHUP_MAX_WALL_TIME,
            },
            Self::Permits => PruneSpec {
                view: "permits",
                key: "id",
                time: "expires_at",
                strict_lt: false,
                batch_size: 5_000,
                max_batches: CATCHUP_MAX_BATCHES,
                max_rows: 30_000,
                max_wall_time: CATCHUP_MAX_WALL_TIME,
            },
            Self::Attempts => PruneSpec {
                view: "login_attempt",
                key: "identifier_hash",
                time: "window_start",
                strict_lt: true,
                batch_size: 2_500,
                max_batches: CATCHUP_MAX_BATCHES,
                max_rows: 15_000,
                max_wall_time: CATCHUP_MAX_WALL_TIME,
            },
            Self::Webhooks => PruneSpec {
                view: "webhook",
                key: "id",
                time: "occurred_at",
                strict_lt: true,
                batch_size: 5_000,
                max_batches: CATCHUP_MAX_BATCHES,
                max_rows: 30_000,
                max_wall_time: CATCHUP_MAX_WALL_TIME,
            },
        }
    }
}

fn next_batch_limit(
    spec: &PruneSpec,
    batches: usize,
    total: u64,
    elapsed: std::time::Duration,
) -> Option<u64> {
    if batches >= spec.max_batches || total >= spec.max_rows || elapsed >= spec.max_wall_time {
        return None;
    }
    Some(std::cmp::Ord::min(spec.batch_size, spec.max_rows - total))
}

async fn prune_once(
    db: &mut PgConnection,
    spec: &PruneSpec,
    before: &str,
    limit: u64,
) -> Result<u64> {
    let table = ("maintenance", spec.view);
    let at = Expr::val(before.to_owned())
        .cast_as("text")
        .cast_as("timestamptz");
    let due = Query::select()
        .column(spec.key)
        .from(table)
        .and_where(if spec.strict_lt {
            Expr::col(spec.time).lt(at)
        } else {
            Expr::col(spec.time).lte(at)
        })
        .order_by(spec.time, Order::Asc)
        .order_by(spec.key, Order::Asc)
        .limit(limit)
        .lock_with_behavior(LockType::Update, LockBehavior::SkipLocked)
        .to_owned();
    let (s, a) = statement(
        Query::delete()
            .from_table(table)
            .and_where(Expr::col(spec.key).in_subquery(due)),
    );
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected())
}

pub(super) async fn prune(db: &mut PgConnection, batch: Batch, before: String) -> Result<u64> {
    let spec = batch.spec();
    let started = std::time::Instant::now();
    let mut total = 0_u64;
    let mut batches = 0_usize;
    while let Some(limit) = next_batch_limit(&spec, batches, total, started.elapsed()) {
        let deleted = prune_once(&mut *db, &spec, &before, limit).await?;
        total = total.saturating_add(deleted);
        batches += 1;
        if deleted < limit {
            break;
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn catchup_bounds_cap_batches_rows_and_wall_time() {
        let webhooks = Batch::Webhooks.spec();
        assert_eq!(
            next_batch_limit(&webhooks, 0, 0, Duration::ZERO),
            Some(5_000)
        );
        assert_eq!(
            next_batch_limit(&webhooks, 5, 27_500, Duration::from_secs(1)),
            Some(2_500)
        );
        assert_eq!(
            next_batch_limit(&webhooks, 6, 30_000, Duration::from_secs(1)),
            None
        );
        assert_eq!(
            next_batch_limit(&webhooks, 2, 30_000, Duration::from_secs(1)),
            None
        );
        assert_eq!(
            next_batch_limit(&webhooks, 1, 5_000, Duration::from_secs(12)),
            None
        );

        let attempts = Batch::Attempts.spec();
        assert_eq!(
            next_batch_limit(&attempts, 0, 0, Duration::ZERO),
            Some(2_500)
        );
        assert_eq!(
            next_batch_limit(&attempts, 5, 14_000, Duration::from_secs(1)),
            Some(1_000)
        );
        assert_eq!(next_batch_limit(&attempts, 6, 15_000, Duration::ZERO), None);

        // Sequential administration prune calls must fit under the 50s job timeout.
        let admin_budget = Batch::Activity.spec().max_wall_time
            + Batch::Plans.spec().max_wall_time
            + Batch::Permits.spec().max_wall_time;
        assert!(admin_budget < Duration::from_secs(50));
    }
}
