//! Relay changes and their journal entries share a transaction and a statement.
//! Readers sign these same builders. Delivery payloads never enter the signature.
use super::{INVALID, PgConnection, Result};
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::{statement, uuid, uuid_set};
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, InsertStatement, JoinType, Keyword, OnConflict,
    Query, SelectStatement, UpdateStatement, WithQuery,
};
use std::sync::LazyLock;

pub(super) struct Outcome<'a> {
    pub state: &'a str,
    pub delay: Option<String>,
    pub outcome: &'a str,
    pub error: Option<&'a str>,
    pub at: Option<String>,
    pub action: Option<String>,
    pub event: Option<String>,
}

fn timestamp(value: Option<&str>) -> Expr {
    Expr::val(value).cast_as("text").cast_as("timestamptz")
}
fn fixed(s: &'static str) -> Expr {
    Expr::Constant(s.into())
}
fn change(push: bool, previous: &'static str) -> UpdateStatement {
    Query::update()
        .table(("private", if push { "relay_push" } else { "relay_email" }))
        .value("lease_until", Expr::Keyword(Keyword::Null))
        .and_where(Expr::col("state").eq(fixed(previous)))
        .returning_col("id")
        .take()
}
fn journal(update: UpdateStatement, insert: InsertStatement) -> WithQuery {
    let mut changed = CommonTableExpression::new();
    changed.table_name("changed").query(update);
    let mut recorded = CommonTableExpression::new();
    recorded.table_name("recorded").query(insert);
    let mut query = WithQuery::new();
    query.cte(changed).cte(recorded).query(
        Query::select()
            .expr(Expr::Constant(1.into()))
            .from("changed")
            .take(),
    );
    query
}

fn mail(action: Expr) -> InsertStatement {
    let rows = Query::select()
        .expr(action.clone())
        .column("id")
        .from("changed")
        .and_where(action.is_not_null())
        .take();
    Query::insert()
        .into_table(("private", "relay_transitions"))
        .columns(["action", "resource_id"])
        .select_from_checked(rows)
        .take()
}
fn push(rows: SelectStatement) -> InsertStatement {
    Query::insert()
        .into_table(("private", "relay_delivery_events"))
        .columns(["id", "action", "resource_id", "created_at"])
        .select_from_checked(rows)
        .on_conflict(OnConflict::column("id").do_nothing().to_owned())
        .take()
}
fn suppressed(at: &str, event: Option<&str>) -> WithQuery {
    let mut update = change(event.is_some(), "leased");
    update
        .value("state", fixed("suppressed"))
        .value("finished_at", timestamp(Some(at)));
    let receipt = if let Some(event) = event {
        push(
            Query::select()
                .expr(uuid(event))
                .expr(fixed("push.delivery_suppressed"))
                .column("id")
                .expr(timestamp(Some(at)))
                .from("changed")
                .take(),
        )
    } else {
        update.value("error_code", fixed("recipient_or_preferences_changed"));
        mail(fixed("mail.delivery_suppressed").cast_as("text"))
    };
    journal(update, receipt)
}

fn expired_query(ids: &[String], at: &str, events: Option<&[String]>) -> WithQuery {
    let mut update = change(events.is_some(), "sending");
    update
        .value("state", fixed("uncertain"))
        .value("finished_at", timestamp(Some(at)))
        .and_where(uuid_set("id", ids));
    let receipt = if let Some(events) = events {
        update.value("error_code", fixed("lease_expired"));
        // Expand in lockstep. Join by original resource, so a stale lease never
        // changes which event key is assigned to another outbox row.
        let expand = |input: &[String]| {
            Expr::from(Func::cust("unnest").arg(Expr::val(input.to_vec()).cast_as("text[]")))
                .cast_as("uuid")
        };
        let pairs = Query::select()
            .expr_as(expand(ids), "resource")
            .expr_as(expand(events), "event_id")
            .take();
        push(
            Query::select()
                .column(("e", "event_id"))
                .expr(fixed("push.delivery_uncertain"))
                .column(("changed", "id"))
                .expr(timestamp(Some(at)))
                .from("changed")
                .join_subquery(
                    JoinType::InnerJoin,
                    pairs,
                    "e",
                    Expr::col(("e", "resource")).equals(("changed", "id")),
                )
                .take(),
        )
    } else {
        update
            .value("error_code", fixed("send_lease_expired"))
            .value("available_at", timestamp(Some(at)));
        mail(fixed("mail.delivery_uncertain").cast_as("text"))
    };
    journal(update, receipt)
}

fn finished(is_push: bool, o: Outcome<'_>) -> WithQuery {
    let mut update = change(is_push, "sending");
    update
        .value("state", o.state)
        .value(
            "available_at",
            Func::coalesce([timestamp(o.delay.as_deref()), Expr::col("available_at")]),
        )
        .value("last_outcome", o.outcome)
        .value("error_code", o.error)
        .value("finished_at", timestamp(o.at.as_deref()));
    let action = Expr::val(o.action).cast_as("text");
    let receipt = if is_push {
        let event = Expr::val(o.event).cast_as("text");
        push(
            Query::select()
                .expr(event.clone().cast_as("uuid"))
                .expr(action)
                .column("id")
                .expr(timestamp(o.at.as_deref()))
                .from("changed")
                .and_where(event.is_not_null())
                .take(),
        )
    } else {
        mail(action)
    };
    journal(update, receipt)
}

fn tested(actor: &str, version: i32, protocol: &str, details: String) -> WithQuery {
    let action = format!("{protocol}_tested");
    let audit = Query::insert()
        .into_table(("private", "relay_audit"))
        .columns(["actor_id", "settings_version", "action", "details"])
        .values_panic([
            uuid(actor),
            Expr::val(version),
            Expr::val(action.clone()),
            Expr::val(details).cast_as("text").cast_as("jsonb"),
        ])
        .returning(Query::returning().expr(Expr::Constant(1.into())))
        .take();
    let mut changed = CommonTableExpression::new();
    changed.table_name("changed").query(audit);
    let insert = Query::insert()
        .into_table(("private", "relay_transitions"))
        .columns(["actor_id", "action"])
        .select_from_checked(
            Query::select()
                .expr(uuid(actor))
                .expr(Expr::val(format!("mail.{action}")))
                .from("changed")
                .take(),
        )
        .take();
    let mut query = WithQuery::new();
    query.cte(changed).query(insert);
    query
}

pub struct RelaySignatures {
    pub email: [&'static str; 3],
    pub push: [&'static str; 3],
    pub connection: &'static str,
}

pub fn relay_signatures() -> &'static RelaySignatures {
    static SQL: LazyLock<[String; 7]> = LazyLock::new(|| {
        let pending = || Outcome {
            state: "pending",
            delay: None,
            outcome: "retry",
            error: None,
            at: None,
            action: None,
            event: None,
        };
        [
            finished(false, pending()),
            suppressed("", None),
            expired_query(&[], "", None),
            finished(true, pending()),
            suppressed("", Some("")),
            expired_query(&[], "", Some(&[])),
            tested("", 0, "", String::new()),
        ]
        .map(|q| statement(&q).0.0)
    });
    static LIST: LazyLock<RelaySignatures> = LazyLock::new(|| RelaySignatures {
        email: [&SQL[0], &SQL[1], &SQL[2]],
        push: [&SQL[3], &SQL[4], &SQL[5]],
        connection: &SQL[6],
    });
    &LIST
}

async fn execute_one(db: &mut PgConnection, query: WithQuery) -> Result<()> {
    let (sql, args) = statement(&query);
    if sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        != 1
    {
        return Err(INVALID);
    }
    Ok(())
}
pub(super) async fn connection(
    db: &mut PgConnection,
    actor: &str,
    version: i32,
    protocol: &str,
    details: String,
) -> Result<()> {
    execute_one(db, tested(actor, version, protocol, details)).await
}
pub(super) async fn expired(
    db: &mut PgConnection,
    ids: Vec<String>,
    at: &str,
    events: Option<Vec<String>>,
) -> Result<()> {
    if events.as_ref().is_some_and(|keys| keys.len() != ids.len()) {
        return Err(INVALID);
    }
    let (sql, args) = statement(&expired_query(&ids, at, events.as_deref()));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
fn fail_leased_expired_query(ids: &[String], at: &str, events: Option<&[String]>) -> WithQuery {
    let mut update = change(events.is_some(), "leased");
    update
        .value("state", fixed("failed"))
        .value("error_code", fixed("lease_expired"))
        .value("finished_at", timestamp(Some(at)))
        .and_where(uuid_set("id", ids));
    let receipt = if let Some(events) = events {
        let expand = |input: &[String]| {
            Expr::from(Func::cust("unnest").arg(Expr::val(input.to_vec()).cast_as("text[]")))
                .cast_as("uuid")
        };
        let pairs = Query::select()
            .expr_as(expand(ids), "resource")
            .expr_as(expand(events), "event_id")
            .take();
        push(
            Query::select()
                .column(("e", "event_id"))
                .expr(fixed("push.delivery_failed"))
                .column(("changed", "id"))
                .expr(timestamp(Some(at)))
                .from("changed")
                .join_subquery(
                    JoinType::InnerJoin,
                    pairs,
                    "e",
                    Expr::col(("e", "resource")).equals(("changed", "id")),
                )
                .take(),
        )
    } else {
        update.value("available_at", timestamp(Some(at)));
        mail(fixed("mail.delivery_failed").cast_as("text"))
    };
    journal(update, receipt)
}

fn fail_prepared_query(at: &str, error_code: &'static str, event: Option<&str>) -> WithQuery {
    let mut update = change(event.is_some(), "leased");
    update
        .value("state", fixed("failed"))
        .value("error_code", fixed(error_code))
        .value("finished_at", timestamp(Some(at)));
    let receipt = if let Some(event) = event {
        push(
            Query::select()
                .expr(uuid(event))
                .expr(fixed("push.delivery_failed"))
                .column("id")
                .expr(timestamp(Some(at)))
                .from("changed")
                .take(),
        )
    } else {
        mail(fixed("mail.delivery_failed").cast_as("text"))
    };
    journal(update, receipt)
}

pub(super) async fn fail_leased_expired(
    db: &mut PgConnection,
    ids: Vec<String>,
    at: &str,
    events: Option<Vec<String>>,
) -> Result<()> {
    if events.as_ref().is_some_and(|keys| keys.len() != ids.len()) {
        return Err(INVALID);
    }
    let (sql, args) = statement(&fail_leased_expired_query(&ids, at, events.as_deref()));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn fail_prepared(
    db: &mut PgConnection,
    at: String,
    error_code: &'static str,
    event: Option<String>,
) -> Result<()> {
    execute_one(db, fail_prepared_query(&at, error_code, event.as_deref())).await
}
pub(super) async fn suppress(
    db: &mut PgConnection,
    at: String,
    event: Option<String>,
) -> Result<()> {
    execute_one(db, suppressed(&at, event.as_deref())).await
}
pub(super) async fn finish(db: &mut PgConnection, push: bool, o: Outcome<'_>) -> Result<()> {
    if o.event.is_some() != (push && o.action.is_some()) {
        return Err(INVALID);
    }
    execute_one(db, finished(push, o)).await
}

#[test]
fn signed_relay_transitions_keep_constant_shapes() {
    let signatures = relay_signatures();
    for is_push in [false, true] {
        let event = is_push.then_some("private-key");
        let at = "private-time";
        let ids = ["private-id".into()];
        let query = finished(
            is_push,
            Outcome {
                state: "accepted",
                delay: Some("private-delay".into()),
                outcome: "accepted",
                error: Some("code"),
                at: Some(at.into()),
                action: Some("private-action".into()),
                event: event.map(String::from),
            },
        );
        let statements = [
            query,
            suppressed(at, event),
            expired_query(&ids, at, is_push.then_some(&ids[..])),
        ]
        .map(|q| statement(&q).0.0);
        let expected = if is_push {
            signatures.push
        } else {
            signatures.email
        };
        for (sql, expected) in statements.iter().zip(expected) {
            assert_eq!(sql, expected);
            assert!(sql.contains("RETURNING"));
            assert!(sql.contains("FROM \"changed\""));
            assert_eq!(sql.contains("relay_delivery_events"), is_push);
        }
    }
    assert_eq!(
        signatures.connection,
        statement(&tested("private", 32, "smtp", "private-details".into()))
            .0
            .0
    );
    for is_push in [false, true] {
        let event = is_push.then_some("private-key");
        let ids = ["private-id".into()];
        let expired_sql = statement(&fail_leased_expired_query(
            &ids,
            "at",
            is_push.then_some(&ids[..]),
        ))
        .0
        .0;
        assert!(expired_sql.contains("RETURNING"));
        assert!(expired_sql.contains("FROM \"changed\""));
        assert!(expired_sql.contains("leased"));
        assert!(expired_sql.contains("failed"));
        assert_eq!(expired_sql.contains("relay_delivery_events"), is_push);
        let prepared_sql = statement(&fail_prepared_query("at", "prepare_failed", event))
            .0
            .0;
        assert!(prepared_sql.contains("RETURNING"));
        assert!(prepared_sql.contains("FROM \"changed\""));
        assert!(prepared_sql.contains("prepare_failed"));
        assert_eq!(prepared_sql.contains("relay_delivery_events"), is_push);
    }
}
