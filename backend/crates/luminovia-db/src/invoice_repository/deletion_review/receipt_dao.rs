//! Audit and deletion receipt stay in one statement. Only the enumerated
//! resource kind is copied to the journal. Both reader gates use this shape.
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::extension::postgres::PgExpr;
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, InsertStatement, OnConflict, Query, WithQuery,
};
use sqlx::PgConnection;
use std::sync::LazyLock;
#[derive(Clone, Copy)]
pub(super) enum Phase {
    Confirmed,
    Completed,
}

fn audit(action: &'static str, target: &str, details: String) -> InsertStatement {
    Query::insert()
        .into_table(("public", "audit_events"))
        .columns(["actor_id", "action", "resource_id", "details"])
        .values_panic([
            crate::invoice_repository::builder::auth_uid(),
            Expr::Constant(action.into()),
            uuid(target),
            Expr::val(details).cast_as("text").cast_as("jsonb"),
        ])
        .take()
}
fn handoff(target: &str, details: String) -> InsertStatement {
    audit("organisation.contact.reassigned", target, details)
}
fn receipt(phase: Phase, target: &str, details: String) -> WithQuery {
    let (action, table) = match phase {
        Phase::Confirmed => ("resource.deletion.confirmed", "deletion_journal_event"),
        Phase::Completed => ("resource.deletion.completed", "removal_journal_event"),
    };
    let fields = ["id", "actor_id", "action", "resource_id", "created_at"];
    let mut source = audit(action, target, details);
    source.returning(Query::returning().columns(fields.into_iter().chain(["details"])));
    let mut recorded = CommonTableExpression::new();
    recorded.table_name("recorded").query(source);
    let kind = Expr::col("details").cast_json_field("kind");
    let rows = Query::select()
        .columns(fields)
        .expr(kind.clone())
        .from("recorded")
        .and_where(kind.is_in([
            "account",
            "job",
            "assignment",
            "organisation",
            "organisation_contact",
            "course_template",
            "course_run",
            "course_session",
            "topic",
            "building_block",
            "announcement",
            "global_event",
        ]))
        .take();
    let mut event = Query::insert();
    event
        .into_table(("private", table))
        .columns(fields.into_iter().chain(["resource_kind"]))
        .select_from_checked(rows)
        .on_conflict(OnConflict::new().do_nothing().to_owned());
    let mut written = CommonTableExpression::new();
    written.table_name("receipt").query(event);
    let mut q = WithQuery::new();
    q.cte(recorded).cte(written).query(
        Query::select()
            .expr(Expr::Constant(1i32.into()))
            .from("recorded")
            .take(),
    );
    q
}
pub(super) async fn record(
    db: &mut PgConnection,
    phase: Phase,
    target: &str,
    details: String,
) -> sqlx::Result<()> {
    let (sql, args) = statement(&receipt(phase, target, details));
    sqlx::query_with(sql, args).fetch_one(db).await?;
    Ok(())
}
pub(super) async fn reassigned(
    db: &mut PgConnection,
    target: &str,
    details: String,
) -> sqlx::Result<()> {
    let (sql, args) = statement(&handoff(target, details));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub fn deletion_audit_statements(view: &str) -> &'static [&'static str] {
    static SQL: LazyLock<[String; 3]> = LazyLock::new(|| {
        [
            statement(&receipt(Phase::Confirmed, "", String::new())).0.0,
            statement(&handoff("", String::new())).0.0,
            statement(&receipt(Phase::Completed, "", String::new())).0.0,
        ]
    });
    static VIEWS: LazyLock<[&str; 3]> = LazyLock::new(|| [&SQL[0], &SQL[1], &SQL[2]]);
    match view {
        "private.deletion_journal_event" => &VIEWS[..2],
        "private.removal_journal_event" => &VIEWS[2..],
        _ => &[],
    }
}
#[test]
fn separate_receipt_scopes() {
    let review = deletion_audit_statements("private.deletion_journal_event");
    let removal = deletion_audit_statements("private.removal_journal_event");
    for (phase, allowed, other) in [
        (Phase::Confirmed, review, removal),
        (Phase::Completed, removal, review),
    ] {
        let sql = statement(&receipt(phase, "target-key", "secret-note".into()))
            .0
            .0;
        assert!(allowed.contains(&sql.as_str()) && !other.contains(&sql.as_str()));
        assert!(!sql.as_str().contains("target-key") && !sql.as_str().contains("secret-note"));
    }
    assert_eq!(review[1], statement(&handoff("target", "notes".into())).0.0);
    assert!(deletion_audit_statements("unknown").is_empty());
}
