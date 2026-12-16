//! These exact statement texts are fingerprinted by the reader installer.
//! Keep all runtime values bound, including the optional activity IDs.
use super::{INVALID, PgConnection, Result};
use crate::invoice_repository::delivery_activity;
use crate::worker_transitions;

pub const DISABLE_GONE: &str = "update private.relay_subscriptions
 set active=false,updated_at=now(),consent_generation=$3
 where id=$1::text::uuid and active and consent_generation=$2 returning consent_generation";

use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, Query, UpdateStatement};

fn disable_query(id: &str, generation: i64, next: i64) -> UpdateStatement {
    Query::update()
        .table(("private", "relay_subscriptions"))
        .value("active", false)
        .value("updated_at", Func::cust("now"))
        .value("consent_generation", next)
        .and_where(Expr::col("id").eq(uuid(id)))
        .and_where(Expr::col("active"))
        .and_where(Expr::col("consent_generation").eq(generation))
        .returning_col("consent_generation")
        .take()
}
pub fn disable_signature() -> &'static str {
    static SQL: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| statement(&disable_query("", 0, 0)).0.0);
    SQL.as_str()
}
#[test]
fn disabling_requires_matching_consent_generation() {
    let (sql, args) = statement(&disable_query("secret", 777, 778));
    assert_eq!(disable_signature(), sql.0);
    assert_eq!(args.0.0.len(), 4);
    assert!(sql.0.contains(r#""consent_generation" = $4"#));
}
pub(super) async fn disable(
    db: &mut PgConnection,
    id: String,
    generation: i64,
    next: i64,
) -> Result<i64> {
    let (sql, args) = statement(&disable_query(&id, generation, next));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn expired(
    db: &mut PgConnection,
    ids: Vec<String>,
    at: &str,
    events: Option<Vec<String>>,
) -> Result<()> {
    let stop = if events.is_some() {
        delivery_activity::EXPIRED
    } else {
        worker_transitions::EXPIRED
    };
    let mut write = sqlx::query(stop).bind(ids).bind(at);
    if let Some(keys) = events {
        write = write.bind(keys);
    }
    write.execute(db).await?;
    Ok(())
}

pub(super) struct Outcome<'a> {
    pub state: &'a str,
    pub delay: Option<String>,
    pub outcome: &'a str,
    pub error: Option<&'a str>,
    pub at: Option<String>,
    pub action: Option<String>,
    pub event: Option<String>,
}
pub(super) async fn finish(db: &mut PgConnection, push: bool, o: Outcome<'_>) -> Result<()> {
    let update = if push {
        delivery_activity::FINISHED
    } else {
        worker_transitions::FINISHED
    };
    let mut write = sqlx::query(update)
        .bind(o.state)
        .bind(o.delay)
        .bind(o.outcome)
        .bind(o.error)
        .bind(o.at);
    if push {
        write = write.bind(o.event);
    }
    if write.bind(o.action).execute(db).await?.rows_affected() != 1 {
        return Err(INVALID);
    }
    Ok(())
}
