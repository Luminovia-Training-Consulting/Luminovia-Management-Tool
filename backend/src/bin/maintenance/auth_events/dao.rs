//! The installer signs the exact bytes for each journal operation.
//! Rebuilding those three statements would invalidate active policies.
use super::{PgConnection, Result, refused};
use luminovia_backend::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, Query};

pub(super) const READ: &str =
    "select id::text,tag,actor,occurred::text from portal_auth_events.pending limit 1024";
pub(super) const ACK: &str =
    "insert into portal_auth_events.acknowledge(id) select unnest($1::text[]::uuid[])";
pub(super) const WRITE:&str = "insert into portal_auth_events.journal(actor_id,action,created_at)
 select actor::uuid,label,occurred::timestamptz from unnest($1::text[],$2::text[],$3::text[]) facts(actor,label,occurred)";

const NS: &str = "portal_auth_events";
type Fact = (String, Option<String>, Option<String>, Option<String>);

pub(super) async fn begin(db: &mut PgConnection, installation: &str) -> Result<String> {
    let (s, a) = statement(
        Query::select().expr(
            Func::cust("pg_catalog.set_config")
                .arg("luminovia.auth_event_installation")
                .arg(installation.to_owned())
                .arg(true),
        ),
    );
    sqlx::query_with(s, a).execute(&mut *db).await?;
    // Keep trigger DDL and a second tick out without blocking GoTrue writes.
    sqlx::query("lock table portal_auth_events.source_lock in share update exclusive mode nowait")
        .execute(&mut *db)
        .await?;
    // An empty signed insert locks only the journal, before pending is read.
    write(db, &[], &[], &[]).await?;
    let (s, a) = statement(
        Query::select()
            .expr(Expr::from(Func::cust("pg_catalog.clock_timestamp")).cast_as("text"))
            .from((NS, "identity"))
            .and_where(Expr::col("ready")),
    );
    sqlx::query_scalar_with(s, a).fetch_one(db).await
}
pub(super) async fn pending(db: &mut PgConnection) -> Result<Vec<Fact>> {
    sqlx::query_as(READ).fetch_all(db).await
}
async fn write(
    db: &mut PgConnection,
    actors: &[Option<String>],
    labels: &[&str],
    dates: &[String],
) -> Result<()> {
    if actors.len() != labels.len() || labels.len() != dates.len() {
        return Err(refused());
    }
    if sqlx::query(WRITE)
        .bind(actors)
        .bind(labels)
        .bind(dates)
        .execute(db)
        .await?
        .rows_affected()
        != labels.len() as u64
    {
        return Err(refused());
    }
    Ok(())
}
pub(super) async fn record(
    db: &mut PgConnection,
    actors: &[Option<String>],
    labels: &[&str],
    dates: &[String],
) -> Result<()> {
    if !labels.is_empty() {
        write(db, actors, labels, dates).await?;
    }
    Ok(())
}
pub(super) async fn acknowledge(db: &mut PgConnection, seen: &[String]) -> Result<()> {
    if !seen.is_empty()
        && sqlx::query(ACK)
            .bind(seen)
            .execute(db)
            .await?
            .rows_affected()
            != seen.len() as u64
    {
        return Err(refused());
    }
    Ok(())
}
pub(super) async fn prune(db: &mut PgConnection) -> Result<()> {
    let source = (NS, "orphans");
    let keys = Query::select()
        .column("id")
        .from(source)
        .limit(1024)
        .to_owned();
    let (s, a) = statement(
        Query::delete()
            .from_table(source)
            .and_where(Expr::col("id").in_subquery(keys)),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
