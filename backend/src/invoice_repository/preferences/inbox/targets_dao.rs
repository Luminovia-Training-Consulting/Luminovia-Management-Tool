//! Only fixed projections may resolve notification targets.
use crate::invoice_repository::builder::{statement, text, uuid_set};
use futures_core::stream::BoxStream;
use sea_query::{Expr, ExprTrait, Func, Order, Query, SelectStatement};
use sqlx::{Error, PgConnection, postgres::PgRow};
pub(super) enum Source {
    Jobs,
    ClaimFacts,
    Appeals,
    Changes,
    Substitutions,
    Sessions,
    Partial,
    Withdrawals,
    Enquiries,
    Invoices,
    Invites,
    Support,
    Contracts,
    Forum,
    Tasks,
    Preparation,
    Timesheets,
    Delivery,
    Announcements,
    Topics,
}
pub(super) async fn facts(
    db: &mut PgConnection,
    source: Source,
    ids: &[&str],
) -> Result<Vec<PgRow>, Error> {
    let (view, fields, strings): (&str, &[&str], &[&str]) = match source {
        Source::Jobs => ("notice_jobs", &["title", "waiting", "status"], &["id"]),
        Source::ClaimFacts => (
            "notice_claim_facts",
            &[
                "title",
                "visible",
                "replaced",
                "decision",
                "decision_reason",
            ],
            &["id", "job_id", "appeal"],
        ),
        Source::Appeals => ("notice_appeals", &["title"], &["id"]),
        Source::Changes => ("notice_changes", &["title"], &["id"]),
        Source::Substitutions => (
            "notice_substitutions",
            &["title", "status"],
            &["id", "expires_at"],
        ),
        Source::Sessions => ("notice_sessions", &["title"], &["id", "job_id"]),
        Source::Partial => ("notice_partial", &["title"], &["id", "job_id"]),
        Source::Withdrawals => ("notice_withdrawals", &["title"], &["id", "job_id"]),
        Source::Enquiries => ("notice_enquiries", &[], &["id"]),
        Source::Invoices => ("notice_invoices", &["number", "mine", "status"], &["id"]),
        Source::Invites => ("notice_invites", &[], &["id", "ends_at"]),
        Source::Support => ("notice_support", &["title"], &["id"]),
        Source::Contracts => ("notice_contracts", &["title"], &["id"]),
        Source::Forum => ("notice_forum", &["title"], &["id"]),
        Source::Tasks => ("notice_tasks", &["title", "escalation"], &["id"]),
        Source::Preparation => ("notice_preparation", &["title"], &["id", "course_run_id"]),
        Source::Timesheets => (
            "notice_timesheets",
            &["title", "time_zone"],
            &["id", "starts_at"],
        ),
        Source::Delivery => ("notice_delivery", &["title"], &["id", "session_id"]),
        Source::Announcements => (
            "notice_announcements",
            &["title_de", "title_en"],
            &["id", "starts_at", "ends_at"],
        ),
        Source::Topics => (
            "notice_topics",
            &["label_en", "label_de"],
            &["id", "valid_until"],
        ),
    };
    let mut q = Query::select();
    for &field in strings {
        q.expr_as(text(field), field);
    }
    let (sql, args) = statement(
        q.columns(fields.iter().copied())
            .from(("private", view))
            .and_where(uuid_set("id", ids)),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) fn keys<'a>(
    db: &'a mut PgConnection,
    ids: &[&str],
) -> BoxStream<'a, Result<PgRow, Error>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("claim_id"), "claim_id")
            .expr_as(text("created_at"), "created_at")
            .expr_as(text("id"), "id")
            .from(("private", "notice_removal_keys"))
            .and_where(uuid_set("claim_id", ids)),
    );
    sqlx::query_with(sql, args).fetch(db)
}
// Keep claim and event IDs paired until binding. PostgreSQL expands the
// two arrays in lockstep; independent ID sets would expose unrelated events.
fn details(selected: impl IntoIterator<Item = (String, String)>) -> SelectStatement {
    let (claims, events): (Vec<_>, Vec<_>) = selected.into_iter().unzip();
    let unpack = |ids: Vec<String>| {
        Func::cust("unnest").arg(Expr::val(ids).cast_as("text[]").cast_as("uuid[]"))
    };
    let pairs = Query::select()
        .expr(unpack(claims))
        .expr(unpack(events))
        .take();
    Query::select()
        .expr_as(text("claim_id"), "claim_id")
        .columns(["reason", "appealable"])
        .from(("private", "notice_removal_details"))
        .and_where(Expr::tuple([Expr::col("claim_id"), Expr::col("id")]).in_subquery(pairs))
        .take()
}
pub(in crate::invoice_repository) fn signatures() -> &'static [&'static str] {
    use std::sync::LazyLock;
    static SQL: LazyLock<String> = LazyLock::new(|| statement(&details([])).0.0);
    static ALLOWED: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    &ALLOWED[..]
}
pub(super) async fn removals(
    db: &mut PgConnection,
    selected: impl IntoIterator<Item = (String, String)>,
) -> Result<Vec<PgRow>, Error> {
    let (sql, args) = statement(&details(selected));
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) fn releases(
    db: &mut PgConnection,
    ids: Vec<String>,
) -> BoxStream<'_, Result<PgRow, Error>> {
    use sea_query::extension::postgres::PgFunc;
    let mut q = Query::select();
    q.expr_as(Expr::col(("r", "id")).cast_as("text"), "id");
    for field in [
        "title",
        "manager",
        "teacher",
        "learner",
        "client",
        "enrolled",
        "premium",
        "standard_only",
    ] {
        q.column(("r", field));
    }
    let (sql, args) = statement(
        q.columns([("g", "weighted"), ("g", "revision")])
            .from_as(("private", "notice_runs"), "r")
            .join_as(
                sea_query::JoinType::LeftJoin,
                ("private", "notice_grade_releases"),
                "g",
                Expr::col(("g", "id")).equals(("r", "id")),
            )
            .and_where(Expr::col(("r", "id")).eq(PgFunc::any(
                Expr::val(ids).cast_as("text[]").cast_as("uuid[]"),
            )))
            .order_by(("r", "id"), Order::Asc)
            .order_by(("g", "released_at"), Order::Desc)
            .order_by(("g", "revision"), Order::Desc)
            .order_by(("g", "review_revision"), Order::Desc),
    );
    sqlx::query_with(sql, args).fetch(db)
}

pub(super) async fn course_start_runs(
    db: &mut PgConnection,
    view: &'static str,
    ids: &[&str],
) -> Result<Vec<(String, String)>, Error> {
    debug_assert!(matches!(
        view,
        "notice_course_start_lecturer" | "notice_course_start_company"
    ));
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .column("title")
            .from(("private", view))
            .and_where(uuid_set("id", ids)),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

#[cfg(test)]
#[test]
fn removal_reader_only_accepts_the_bound_pair_lookup() {
    let selected = [
        ("claim-b".to_owned(), "event-a".to_owned()),
        ("claim-a".to_owned(), "event-b".to_owned()),
    ];
    let (sql, args) = statement(&details(selected));
    let allowed = crate::invoice_repository::revision_statements("notice_removal_details");
    assert_eq!(allowed, [sql.0.as_str()]);
    assert_eq!(sql.0.matches("unnest(").count(), 2);
    assert!(sql.0.contains(r#"("claim_id", "id") IN"#));
    assert!(!sql.0.contains("claim-b") && !sql.0.contains("event-a"));
    assert_eq!(args.0.0.len(), 2);
    assert_eq!(
        args.0.0[0],
        sea_query::Value::from(vec!["claim-b".to_owned(), "claim-a".to_owned()])
    );
    assert_eq!(
        args.0.0[1],
        sea_query::Value::from(vec!["event-a".to_owned(), "event-b".to_owned()])
    );
}

#[cfg(test)]
#[path = "targets_dao_pg_test.rs"]
mod isolated_pg_test;
