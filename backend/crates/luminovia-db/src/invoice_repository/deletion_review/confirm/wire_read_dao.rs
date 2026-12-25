//! Actor visibility reads and locks for deletion confirmation.
//! Each gate runs on the caller's transaction before the active actor check.
use super::*;
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, LockType, Order, Query};

#[derive(Clone, Copy)]
pub(super) enum ActorGate {
    Profile,
    Roles,
    Memberships,
    Organisations,
}

fn actor() -> Expr {
    crate::invoice_repository::builder::auth_uid()
}

fn active_actor() -> sea_query::SelectStatement {
    let mut q = Query::select().to_owned();
    q.column("id")
        .from(("public", "profiles"))
        .and_where(Expr::col("id").eq(actor()))
        .and_where(Expr::col("active"));
    q
}

fn gate_query(gate: ActorGate) -> sea_query::SelectStatement {
    match gate {
        ActorGate::Profile => {
            let mut q = active_actor();
            q.lock(LockType::Share);
            q
        }
        ActorGate::Roles | ActorGate::Memberships => {
            let (table, column) = match gate {
                ActorGate::Roles => ("user_roles", "role"),
                _ => ("client_organisation_memberships", "organisation_id"),
            };
            let mut q = Query::select().to_owned();
            q.column(column)
                .from(("public", table))
                .and_where(Expr::col("user_id").eq(actor()))
                .order_by(column, Order::Asc)
                .lock(LockType::Share);
            q
        }
        ActorGate::Organisations => {
            let mut members = Query::select();
            members
                .column("organisation_id")
                .from(("public", "client_organisation_memberships"))
                .and_where(Expr::col("user_id").eq(actor()));
            let mut q = Query::select().to_owned();
            q.column("id")
                .from(("public", "organisations"))
                .and_where(Expr::col("id").in_subquery(members.to_owned()))
                .order_by("id", Order::Asc)
                .lock(LockType::Share);
            q
        }
    }
}

/// Drain each shared lock query before proceeding to the next gate.
pub(super) async fn lock_actor_gate(db: &mut PgConnection, gate: ActorGate) -> Result<()> {
    let (sql, args) = statement(&gate_query(gate));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

/// Check the active actor after all locks have been acquired.
pub(super) async fn require_active_actor(
    db: &mut PgConnection,
) -> Result<Option<sqlx::postgres::PgRow>> {
    let (sql, args) = statement(&active_actor());
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

/// Lock the job before its course run, using the same membership subquery as
/// the confirmation path. Each statement locks only its outer relation.
pub(super) async fn lock_job_scope(db: &mut PgConnection, id: &str) -> Result<()> {
    use crate::invoice_repository::builder::uuid;

    let mut job = Query::select().to_owned();
    job.column("id")
        .from(("public", "jobs"))
        .and_where(Expr::col("id").eq(uuid(id)))
        .lock(LockType::Share);
    let (sql, args) = statement(&job);
    sqlx::query_with(sql, args).execute(&mut *db).await?;

    let mut runs = Query::select().to_owned();
    runs.column("course_run_id")
        .from(("public", "jobs"))
        .and_where(Expr::col("id").eq(uuid(id)));
    let mut course = Query::select().to_owned();
    course
        .column("id")
        .from(("public", "course_runs"))
        .and_where(Expr::col("id").in_subquery(runs))
        .lock(LockType::Share);
    let (sql, args) = statement(&course);
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

/// Recheck the actor's unexpired plan after acquiring the graph locks.
pub(super) async fn require_live_plan(db: &mut PgConnection, plan: &str) -> Result<bool> {
    use crate::invoice_repository::builder::uuid;
    let mut q = Query::select().to_owned();
    q.column("id")
        .from(("private", "deletion_plans"))
        .and_where(Expr::col("id").eq(uuid(plan)))
        .and_where(Expr::col("actor_id").eq(actor()))
        .and_where(Expr::col("expires_at").gt(Func::cust("pg_catalog.clock_timestamp")));
    let (sql, args) = statement(&q);
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
