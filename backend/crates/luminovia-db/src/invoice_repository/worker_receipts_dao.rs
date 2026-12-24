//! Dedicated worker writes. The installer signs the same builders as the workers.
use super::builder::{statement, text, uuid};
use crate::invoice_repository::builder::SelectFromChecked as _;
use sea_query::{CommonTableExpression, Expr, ExprTrait, OnConflict, Query, WithQuery};
use sqlx::{Error, PgConnection, postgres::PgQueryResult};
use std::sync::LazyLock;
fn payload(s: String) -> Expr {
    Expr::val(s).cast_as("text").cast_as("jsonb")
}
fn enquiry(sender: &str, key: &str, data: String) -> WithQuery {
    let insert = Query::insert()
        .into_table(("private", "entry_worker_enquiry"))
        .columns(["sender_hash", "submission_id", "payload"])
        .values_panic([Expr::val(sender.to_owned()), uuid(key), payload(data)])
        .returning_col("id")
        .take();
    let mut received = CommonTableExpression::new();
    received.table_name("received").query(insert);
    let event = Query::insert()
        .into_table(("private", "journal_enquiry"))
        .columns(["action", "resource_id"])
        .select_from_checked(
            Query::select()
                .expr(Expr::Constant("enquiry.received".into()))
                .column("id")
                .from("received")
                .take(),
        )
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .take();
    let mut receipt = CommonTableExpression::new();
    receipt.table_name("receipt").query(event);
    let mut q = WithQuery::new();
    q.cte(received)
        .cte(receipt)
        .query(Query::select().expr(text("id")).from("received").take());
    q
}
pub fn enquiry_signature() -> &'static str {
    static SQL: LazyLock<String> = LazyLock::new(|| statement(&enquiry("", "", String::new())).0.0);
    &SQL
}
pub(super) async fn receive(
    db: &mut PgConnection,
    sender: &str,
    key: &str,
    data: String,
) -> Result<String, Error> {
    let (sql, args) = statement(&enquiry(sender, key, data));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
fn stage(data: String) -> sea_query::InsertStatement {
    let source = Query::select()
        .column("actor")
        .expr(Expr::Constant(
            "course.lti_dynamic_registration_staged".into(),
        ))
        .column("run_id")
        .expr(payload(data))
        .from(("private", "lw_manager"))
        .take();
    Query::insert()
        .into_table(("private", "lw_audit"))
        .columns(["actor_id", "action", "resource_id", "details"])
        .select_from_checked(source)
        .take()
}
pub fn staged_signature() -> &'static str {
    static SQL: LazyLock<String> = LazyLock::new(|| statement(&stage(String::new())).0.0);
    &SQL
}
pub(super) async fn staged(db: &mut PgConnection, data: String) -> Result<PgQueryResult, Error> {
    let (sql, args) = statement(&stage(data));
    sqlx::query_with(sql, args).execute(db).await
}
fn publish(state: &str, version: i32, revision: i32) -> sea_query::UpdateStatement {
    Query::update()
        .table(("portal_publication", "publish"))
        .value("status", state.to_owned())
        .value("lifecycle_version", revision)
        .and_where(Expr::col("lifecycle_version").eq(version))
        .and_where(Expr::col("status").eq(Expr::Constant("draft".into())))
        .take()
}
pub fn publication_signature() -> &'static str {
    static SQL: LazyLock<String> = LazyLock::new(|| statement(&publish("", 0, 0)).0.0);
    &SQL
}
pub async fn publish_job(
    db: &mut PgConnection,
    state: &str,
    version: i32,
    revision: i32,
) -> Result<PgQueryResult, Error> {
    let (sql, args) = statement(&publish(state, version, revision));
    sqlx::query_with(sql, args).execute(db).await
}
#[test]
fn worker_scopes_bind_all_request_values() {
    assert_eq!(
        enquiry_signature(),
        statement(&enquiry("sender", "key", "data".into())).0.0
    );
    assert_eq!(staged_signature(), statement(&stage("private".into())).0.0);
    assert_eq!(
        publication_signature(),
        statement(&publish("published", 123, 124)).0.0
    );
    assert!(!publication_signature().contains("published"));
}

fn publication(actor: Option<&str>, action: &str, id: &str, details: String) -> WithQuery {
    let source = Query::insert()
        .into_table(("portal_publication", "journal_source"))
        .columns(["actor_id", "action", "resource_id", "details"])
        .values_panic([
            Expr::val(actor.map(str::to_owned))
                .cast_as("text")
                .cast_as("uuid"),
            Expr::val(action.to_owned()),
            uuid(id),
            payload(details),
        ])
        .take();
    super::scoped_worker_dao::receipt(
        source,
        "portal_publication",
        "journal_event",
        Expr::col("action").eq(Expr::Constant("job.lifecycle.published".into())),
    )
}
pub fn publication_audit_signature() -> &'static str {
    static SQL: LazyLock<String> =
        LazyLock::new(|| statement(&publication(None, "", "", String::new())).0.0);
    &SQL
}
pub async fn record_publication(
    db: &mut PgConnection,
    actor: Option<&str>,
    action: &str,
    id: &str,
    details: String,
) -> Result<PgQueryResult, Error> {
    let (sql, args) = statement(&publication(actor, action, id, details));
    sqlx::query_with(sql, args).execute(db).await
}

fn rotation(ids: Vec<String>, old: Vec<i64>, next: Vec<i64>) -> sea_query::UpdateStatement {
    use sea_query::{Func, IntoIden, TableRef};
    let versions = |v: Vec<i64>| Func::cust("unnest").arg(Expr::val(v).cast_as("bigint[]"));
    let batch = Query::select()
        .expr_as(
            Func::cust("unnest").arg(Expr::val(ids).cast_as("text[]").cast_as("uuid[]")),
            "device_id",
        )
        .expr_as(versions(old), "prior")
        .expr_as(versions(next), "next_generation")
        .take();
    Query::update()
        .table(("portal_push", "devices"))
        .value("active", Expr::Constant(false.into()))
        .value("updated_at", Func::cust("transaction_timestamp"))
        .value(
            "consent_generation",
            Expr::col(("batch", "next_generation")),
        )
        .from(TableRef::SubQuery(Box::new(batch), "batch".into_iden()))
        .and_where(Expr::col(("devices", "id")).equals(("batch", "device_id")))
        .and_where(Expr::col(("devices", "active")))
        .and_where(Expr::col(("devices", "consent_generation")).equals(("batch", "prior")))
        .take()
}
pub fn rotation_signature() -> &'static str {
    static SQL: LazyLock<String> =
        LazyLock::new(|| statement(&rotation(vec![], vec![], vec![])).0.0);
    &SQL
}
pub async fn rotate_devices(
    db: &mut PgConnection,
    ids: Vec<String>,
    old: Vec<i64>,
    next: Vec<i64>,
) -> Result<u64, Error> {
    if ids.len() != old.len() || ids.len() != next.len() {
        return Err(Error::Protocol("unpaired consent generations".into()));
    }
    let (sql, args) = statement(&rotation(ids, old, next));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
#[test]
fn operator_writes_keep_scope_and_generation_checks() {
    let (sql, args) = statement(&rotation(vec!["device".into()], vec![11], vec![12]));
    assert_eq!(rotation_signature(), sql.0);
    assert_eq!(args.0.0.len(), 3);
    assert!(
        sql.0
            .contains(r#""devices"."consent_generation" = "batch"."prior""#)
    );
    assert!(sql.0.contains(r#""devices"."active""#));
    let (sql, args) = statement(&publication(
        Some("actor"),
        "course.published",
        "course",
        "data".into(),
    ));
    assert_eq!(publication_audit_signature(), sql.0);
    assert_eq!(args.0.0.len(), 4);
    assert!(sql.0.contains("job.lifecycle.published") && !sql.0.contains("course.published"));
}
