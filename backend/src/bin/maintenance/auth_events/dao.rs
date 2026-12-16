//! Both service and installer use the same fixed shapes even for empty batches.
use super::{PgConnection, Result, refused};
use luminovia_backend::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, Query};

const NS: &str = "portal_auth_events";
type Fact = (String, Option<String>, Option<String>, Option<String>);

fn read_query() -> sea_query::SelectStatement {
    use luminovia_backend::invoice_repository::builder::text;
    Query::select()
        .expr(text("id"))
        .columns(["tag", "actor"])
        .expr(text("occurred"))
        .from((NS, "pending"))
        .limit(1024)
        .take()
}
fn ack_query(seen: Vec<String>) -> sea_query::InsertStatement {
    let rows = Query::select()
        .expr(Func::cust("unnest").arg(Expr::val(seen).cast_as("text[]").cast_as("uuid[]")))
        .take();
    Query::insert()
        .into_table((NS, "acknowledge"))
        .columns(["id"])
        .select_from(rows)
        .expect("one acknowledgement key")
        .take()
}
fn journal_query(
    actors: &[Option<String>],
    labels: &[&str],
    dates: &[String],
) -> sea_query::InsertStatement {
    // PostgreSQL expands the three bound arrays in lockstep. Empty strings
    // represent absent actors only, since actor IDs were validated as UUIDs.
    let expand = |v: Vec<String>| Func::cust("unnest").arg(Expr::val(v).cast_as("text[]"));
    let batch = Query::select()
        .expr_as(
            expand(
                actors
                    .iter()
                    .map(|a| a.as_deref().unwrap_or_default().to_owned())
                    .collect(),
            ),
            "actor",
        )
        .expr_as(
            expand(labels.iter().map(|s| (*s).to_owned()).collect()),
            "label",
        )
        .expr_as(expand(dates.to_vec()), "occurred")
        .take();
    let rows = Query::select()
        .expr(
            Expr::from(
                Func::cust("nullif")
                    .arg(Expr::col("actor"))
                    .arg(Expr::Constant("".into())),
            )
            .cast_as("uuid"),
        )
        .column("label")
        .expr(Expr::col("occurred").cast_as("timestamptz"))
        .from_subquery(batch, "facts")
        .take();
    Query::insert()
        .into_table((NS, "journal"))
        .columns(["actor_id", "action", "created_at"])
        .select_from(rows)
        .expect("three journal fields")
        .take()
}
pub(super) fn signatures() -> [String; 3] {
    [
        statement(&read_query()).0.0,
        statement(&ack_query(vec![])).0.0,
        statement(&journal_query(&[], &[], &[])).0.0,
    ]
}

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
    let (sql, args) = statement(&read_query());
    sqlx::query_as_with(sql, args).fetch_all(db).await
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
    let (sql, args) = statement(&journal_query(actors, labels, dates));
    if sqlx::query_with(sql, args)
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
    if seen.is_empty() {
        return Ok(());
    }
    let (sql, args) = statement(&ack_query(seen.to_vec()));
    if sqlx::query_with(sql, args)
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

#[test]
fn journal_scope_is_identical_for_locks_and_batches() {
    let [read, ack, write] = signatures();
    assert!(read.contains("pending") && read.contains("LIMIT"));
    assert_eq!(
        ack,
        statement(&ack_query(vec!["first".into(), "second".into()]))
            .0
            .0
    );
    let command = journal_query(
        &[None, Some("user".into())],
        &["invite", "delete"],
        &["time1".into(), "time2".into()],
    );
    let (sql, args) = statement(&command);
    assert_eq!(write, sql.0);
    assert_eq!(args.0.0.len(), 3);
    assert!(write.contains("nullif") && !write.contains("user"));
}
