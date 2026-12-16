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
/// Derive a journal receipt strictly from data accepted by the scoped
/// source projection. The original source count survives filtered actions.
pub(super) fn receipt(
    mut source: InsertStatement,
    schema: &'static str,
    journal: &'static str,
    allowed: Expr,
) -> WithQuery {
    let columns = ["id", "actor_id", "action", "resource_id", "created_at"];
    source.returning(Query::returning().columns(columns));
    let rows = Query::select()
        .columns(columns)
        .from("changed")
        .and_where(allowed)
        .take();
    let event = Query::insert()
        .into_table((schema, journal))
        .columns(columns)
        .select_from(rows)
        .expect("fixed journal columns")
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .take();
    recorded(source, event)
}
fn integration(actor: &str, course: &str, details: String) -> WithQuery {
    let source = Query::insert()
        .into_table(("private", "ciw_journal_source"))
        .columns(["actor_id", "action", "resource_id", "details"])
        .values_panic([
            uuid(actor),
            fixed("course.enrolment.changed"),
            uuid(course),
            Expr::val(details).cast_as("text").cast_as("jsonb"),
        ])
        .take();
    receipt(
        source,
        "private",
        "ciw_journal_event",
        Expr::col("action").eq(fixed("course.enrolment.changed")),
    )
}

fn assignment(job: &str, details: String) -> WithQuery {
    let action = fixed("assignment.deletion.applied");
    let source = Query::insert()
        .into_table(("private", "removal_assignment_journal_source"))
        .columns(["actor_id", "action", "resource_id", "details"])
        .values_panic([
            sea_query::Func::cust("auth.uid").into(),
            action.clone(),
            uuid(job),
            Expr::val(details).cast_as("text").cast_as("jsonb"),
        ])
        .take();
    receipt(
        source,
        "private",
        "removal_journal_event",
        Expr::col("action").eq(action),
    )
}
pub fn assignment_signature() -> &'static str {
    static SQL: LazyLock<String> = LazyLock::new(|| statement(&assignment("", String::new())).0.0);
    &SQL
}
pub(super) async fn record_assignment(
    db: &mut PgConnection,
    job: &str,
    details: String,
) -> Result<PgQueryResult, Error> {
    let (sql, args) = statement(&assignment(job, details));
    sqlx::query_with(sql, args).execute(db).await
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
    upload(source)
}

// The row count comes from the guarded version UPDATE even for a rejected
// file or an empty upload-origin scope. Only clean, verified rows are logged.
fn upload(source: sea_query::UpdateStatement) -> WithQuery {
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
    audit_row("billing_worker_audit", actor, action, document)
}
fn audit_row(view: &'static str, actor: &str, action: &str, document: &str) -> InsertStatement {
    Query::insert()
        .into_table(("private", view))
        .columns(["actor_id", "action", "resource_id"])
        .values_panic([uuid(actor), Expr::val(action.to_owned()), uuid(document)])
        .take()
}

pub(super) enum ScanWrite<'a> {
    File,
    Learning { previous: &'a str },
}
impl ScanWrite<'_> {
    fn query(&self, state: &str, hash: Option<&str>, scanner: Option<&str>) -> WithQuery {
        let view = match self {
            Self::File => "file_worker_scan_version",
            Self::Learning { .. } => "learning_worker_version",
        };
        let mut write = Query::update();
        write
            .table(("private", view))
            .value("status", state.to_owned())
            .value("sha256", hash.map(str::to_owned))
            .value("scanner_version", scanner.map(str::to_owned))
            .returning(Query::returning().columns(["id", "status", "sha256", "scanner_version"]));
        if let Self::Learning { previous } = self {
            write.and_where(Expr::col("status").eq((*previous).to_owned()));
        }
        upload(write)
    }
    fn audit(&self, actor: &str, action: &str, document: &str) -> InsertStatement {
        let view = match self {
            Self::File => "file_worker_scan_audit",
            Self::Learning { .. } => "learning_worker_audit",
        };
        audit_row(view, actor, action, document)
    }
    pub(super) async fn save(
        &self,
        db: &mut PgConnection,
        state: &str,
        hash: Option<&str>,
        scanner: Option<&str>,
    ) -> Result<PgQueryResult, Error> {
        let (sql, args) = statement(&self.query(state, hash, scanner));
        sqlx::query_with(sql, args).execute(db).await
    }
    pub(super) async fn log(
        &self,
        db: &mut PgConnection,
        actor: &str,
        action: &str,
        document: &str,
    ) -> Result<(), Error> {
        let (sql, args) = statement(&self.audit(actor, action, document));
        sqlx::query_with(sql, args).execute(db).await?;
        Ok(())
    }
}
const SCANNERS: [ScanWrite<'static>; 2] = [ScanWrite::File, ScanWrite::Learning { previous: "" }];
pub fn upload_signatures() -> [&'static str; 2] {
    static SQL: LazyLock<[String; 2]> =
        LazyLock::new(|| SCANNERS.map(|scope| statement(&scope.query("", None, None)).0.0));
    SQL.each_ref().map(String::as_str)
}
pub fn scan_audit_signatures() -> [&'static str; 2] {
    static SQL: LazyLock<[String; 2]> =
        LazyLock::new(|| SCANNERS.map(|scope| statement(&scope.audit("", "", "")).0.0));
    SQL.each_ref().map(String::as_str)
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

#[test]
fn signed_uploads_preserve_the_guard_on_learning_versions() {
    let [file, learning] = upload_signatures();
    assert!(file.contains("file_worker_scan_version"));
    assert!(learning.contains("learning_worker_version"));
    let source = |q: &'static str| q.split_once("RETURNING").unwrap().0;
    assert!(!source(file).contains("WHERE"));
    assert!(source(learning).contains("WHERE"));
    let scopes = [
        ScanWrite::File,
        ScanWrite::Learning {
            previous: "secret prior state",
        },
    ];
    for ((scope, signature), audit) in scopes
        .into_iter()
        .zip(upload_signatures())
        .zip(scan_audit_signatures())
    {
        for (hash, scanner) in [(None, None), (Some("secret hash"), Some("secret scanner"))] {
            let (sql, _) = statement(&scope.query("secret state", hash, scanner));
            assert_eq!(sql.0, signature);
            assert!(!signature.contains("secret"));
            assert!(
                signature.contains("journal_upload_origin")
                    && signature.contains("scanner_version")
                    && signature.contains("ON CONFLICT")
                    && signature.contains("DO NOTHING")
            );
        }
        assert_eq!(
            statement(&scope.audit("secret actor", "secret action", "secret doc"))
                .0
                .0,
            audit
        );
        assert!(!audit.contains("secret"));
    }
    let [file, learning] = scan_audit_signatures();
    assert!(file.contains("file_worker_scan_audit"));
    assert!(learning.contains("learning_worker_audit"));
}
#[test]
fn assignment_details_are_not_copied_into_the_receipt() {
    let (sql, _) = statement(&assignment("secret job", "secret details".into()));
    assert_eq!(sql.0, assignment_signature());
    assert!(!sql.0.contains("secret"));
    assert!(sql.0.contains("assignment.deletion.applied"));
    assert!(sql.0.contains("removal_assignment_journal_source"));
    assert!(sql.0.contains("removal_journal_event"));
    assert_eq!(sql.0.matches("\"details\"").count(), 1);
}
