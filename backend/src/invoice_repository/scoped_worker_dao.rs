//! Typed service-role writes. Journal rows only derive from an accepted source
//! row. The installer signs the same statements as these workers execute.
use super::builder::{statement, uuid};
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, InsertStatement, JoinType, OnConflict, Query,
    SubQueryStatement, WithQuery, extension::postgres::PgBinOper,
};
use sqlx::{Error, PgConnection, postgres::PgQueryResult};
use std::sync::LazyLock;
fn fixed(s: &'static str) -> Expr {
    Expr::Constant(s.into())
}
fn recorded(source: impl Into<SubQueryStatement>, event: InsertStatement) -> WithQuery {
    let mut changed = CommonTableExpression::new();
    changed.table_name("changed").query(source);
    let mut receipt = CommonTableExpression::new();
    receipt.table_name("receipt").query(event);
    let mut query = WithQuery::new();
    query.cte(changed).cte(receipt).query(
        Query::select()
            .expr(Expr::Constant(1.into()))
            .from("changed")
            .take(),
    );
    query
}
fn enrol(course: &str, user: &str, actor: &str, at: String) -> WithQuery {
    let source = Query::insert()
        .into_table(("private", "ciw_enrol"))
        .columns(["course_run_id", "user_id", "status", "enrolled_by"])
        .values_panic([uuid(course), uuid(user), fixed("enrolled"), uuid(actor)])
        .returning(Query::returning().columns(["course_run_id", "user_id"]))
        .take();
    let rows = Query::select()
        .column(("a", "organisation_id"))
        .expr(fixed("course_enrolment_changed"))
        .expr(Expr::val(at).cast_as("text").cast_as("timestamptz"))
        .from("changed")
        .join_as(
            JoinType::InnerJoin,
            ("private", "ciw_participant_courses"),
            "a",
            Expr::col(("changed", "course_run_id"))
                .equals(("a", "course_run_id"))
                .and(Expr::col(("changed", "user_id")).equals(("a", "user_id"))),
        )
        .take();
    let receipt = Query::insert()
        .into_table(("private", "ciw_participant_events"))
        .columns(["organisation_id", "kind", "occurred_at"])
        .select_from(rows)
        .expect("fixed participant event")
        .take();
    recorded(source, receipt)
}
fn integration(actor: &str, course: &str, details: String) -> WithQuery {
    let columns = ["id", "actor_id", "action", "resource_id", "created_at"];
    let source = Query::insert()
        .into_table(("private", "ciw_journal_source"))
        .columns(["actor_id", "action", "resource_id", "details"])
        .values_panic([
            uuid(actor),
            fixed("course.enrolment.changed"),
            uuid(course),
            Expr::val(details).cast_as("text").cast_as("jsonb"),
        ])
        .returning(Query::returning().columns(columns))
        .take();
    let rows = Query::select()
        .columns(columns)
        .from("changed")
        .and_where(Expr::col("action").eq(fixed("course.enrolment.changed")))
        .take();
    let receipt = Query::insert()
        .into_table(("private", "ciw_journal_event"))
        .columns(columns)
        .select_from(rows)
        .expect("fixed journal columns")
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .take();
    recorded(source, receipt)
}
fn scan(hash: &str, scanner: &str, version: &str, document: &str) -> WithQuery {
    let source = Query::update()
        .table(("private", "billing_worker_version"))
        .value("status", fixed("clean"))
        .value("sha256", hash.to_owned())
        .value("scanner_version", scanner.to_owned())
        .and_where(Expr::col("id").eq(uuid(version)))
        .and_where(Expr::col("document_id").eq(uuid(document)))
        .and_where(Expr::col("status").eq(fixed("scanning")))
        .returning(Query::returning().columns(["id", "status", "sha256", "scanner_version"]))
        .take();
    let rows = Query::select()
        .column(("v", "uploaded_by"))
        .expr(fixed("document.uploaded"))
        .column(("v", "document_id"))
        .from("changed")
        .join_as(
            JoinType::InnerJoin,
            ("private", "journal_upload_origin"),
            "v",
            Expr::col(("v", "id")).equals(("changed", "id")),
        )
        .and_where(Expr::col(("changed", "status")).eq(fixed("clean")))
        .and_where(
            Expr::col(("changed", "sha256")).binary(PgBinOper::Regex, fixed("^[0-9a-f]{64}$")),
        )
        .and_where(Expr::col(("changed", "scanner_version")).is_not_null())
        .take();
    let receipt = Query::insert()
        .into_table(("private", "journal_upload"))
        .columns(["actor_id", "action", "resource_id"])
        .select_from(rows)
        .expect("fixed upload journal")
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .take();
    recorded(source, receipt)
}
fn audit(actor: &str, action: &str, document: &str) -> InsertStatement {
    Query::insert()
        .into_table(("private", "billing_worker_audit"))
        .columns(["actor_id", "action", "resource_id"])
        .values_panic([uuid(actor), Expr::val(action.to_owned()), uuid(document)])
        .take()
}
pub fn enrol_signature() -> &'static str {
    static SQL: LazyLock<String> =
        LazyLock::new(|| statement(&enrol("", "", "", String::new())).0.0);
    &SQL
}
pub fn integration_signature() -> &'static str {
    static SQL: LazyLock<String> =
        LazyLock::new(|| statement(&integration("", "", String::new())).0.0);
    &SQL
}
pub fn scan_signature() -> &'static str {
    static SQL: LazyLock<String> = LazyLock::new(|| statement(&scan("", "", "", "")).0.0);
    &SQL
}
pub fn audit_signature() -> &'static str {
    static SQL: LazyLock<String> = LazyLock::new(|| statement(&audit("", "", "")).0.0);
    &SQL
}
pub(super) async fn register(
    db: &mut PgConnection,
    course: &str,
    user: &str,
    actor: &str,
) -> Result<PgQueryResult, Error> {
    let (sql, args) = statement(&enrol(course, user, actor, super::period::write_time()));
    sqlx::query_with(sql, args).execute(db).await
}
pub(super) async fn journal(
    db: &mut PgConnection,
    actor: &str,
    course: &str,
    details: String,
) -> Result<PgQueryResult, Error> {
    let (sql, args) = statement(&integration(actor, course, details));
    sqlx::query_with(sql, args).execute(db).await
}
pub(super) async fn verify(
    db: &mut PgConnection,
    hash: &str,
    scanner: &str,
    version: &str,
    document: &str,
) -> Result<PgQueryResult, Error> {
    let (sql, args) = statement(&scan(hash, scanner, version, document));
    sqlx::query_with(sql, args).execute(db).await
}
pub(super) async fn log_scan(
    db: &mut PgConnection,
    actor: &str,
    action: &str,
    document: &str,
) -> Result<PgQueryResult, Error> {
    let (sql, args) = statement(&audit(actor, action, document));
    sqlx::query_with(sql, args).execute(db).await
}
#[test]
fn worker_scopes_sign_only_the_bound_shape() {
    assert_eq!(
        scan_signature(),
        statement(&scan("private", "scanner", "version", "document"))
            .0
            .0
    );
    assert_eq!(
        audit_signature(),
        statement(&audit("actor", "action", "document")).0.0
    );
    assert_eq!(
        enrol_signature(),
        statement(&enrol("course", "user", "actor", "time".into()))
            .0
            .0
    );
    assert_eq!(
        integration_signature(),
        statement(&integration("actor", "course", "details".into()))
            .0
            .0
    );
}
