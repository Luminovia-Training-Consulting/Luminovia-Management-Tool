//! Dedicated worker writes. The installer signs the same builders as the workers.
use super::builder::{statement, text, uuid};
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
        .select_from(
            Query::select()
                .expr(Expr::Constant("enquiry.received".into()))
                .column("id")
                .from("received")
                .take(),
        )
        .expect("two receipt fields")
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
        .select_from(source)
        .expect("fixed audit source")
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
