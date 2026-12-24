use super::{LIMIT, PgConnection, PgRow, Result, bounded};
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Order, Query};

use sea_query::{JoinType, SelectStatement};
use std::sync::LazyLock;
fn session() -> SelectStatement {
    let event = |actions: &[&'static str]| {
        Expr::exists(
            Query::select()
                .column("submission_id")
                .from(("private", "evidence_events"))
                .and_where(Expr::col("submission_id").equals(("v", "id")))
                .and_where(
                    text("action").eq(sea_query::extension::postgres::PgFunc::any(
                        Expr::val(actions.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>())
                            .cast_as("text[]"),
                    )),
                )
                .take(),
        )
    };
    let mut q = Query::select();
    q.expr_as(Expr::col(("r", "id")).cast_as("text"), "session_id");
    for column in [
        "claim_id",
        "job_id",
        "course_run_id",
        "starts_at",
        "ends_at",
        "draft",
        "lecturer_id",
    ] {
        q.expr_as(Expr::col(("r", column)).cast_as("text"), column);
    }
    for column in [
        "title",
        "display_name",
        "time_zone",
        "status",
        "version",
        "own",
        "manager",
        "teacher",
        "member",
        "claim_status",
    ] {
        q.column(("r", column));
    }
    q.expr_as(Expr::col(("r", "released_at")).is_null(), "active");
    for column in ["id", "actual_start", "actual_end", "created_at"] {
        q.expr_as(Expr::col(("v", column)).cast_as("text"), column);
    }
    q.columns([
        ("v", "revision"),
        ("v", "outcome"),
        ("v", "notes"),
        ("v", "correction_reason"),
    ])
    .expr_as(Expr::col(("v", "time_zone")), "submission_zone")
    .expr_as(event(&["customer_confirmed"]), "customer_confirmed")
    .expr_as(event(&["disputed", "correction_requested"]), "reopened")
    .from_as(("private", "evidence_sessions"), "r")
    .join_as(
        JoinType::LeftJoin,
        ("private", "evidence_submissions"),
        "v",
        Expr::col(("v", "id"))
            .equals(("r", "latest_submission_id"))
            .and(Expr::col(("v", "session_id")).equals(("r", "id"))),
    );
    q
}
pub(super) async fn item(db: &mut PgConnection, key: &str) -> Result<Option<PgRow>> {
    let (sql, args) = statement(session().and_where(Expr::col(("r", "id")).eq(uuid(key))));
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) enum Scope {
    Own,
    Customer,
    Management,
}
pub(super) async fn list(
    db: &mut PgConnection,
    scope: Scope,
    cursor: &super::Cursor,
) -> Result<Vec<PgRow>> {
    let mut q = session();
    match scope {
        Scope::Own => {
            q.and_where(Expr::col(("r", "own")));
        }
        Scope::Customer => {
            q.and_where(Expr::col(("r", "member")))
                .and_where(Expr::col(("r", "status")).cast_as("text").eq("confirmed"));
        }
        Scope::Management => {}
    }
    if let Some((at, key)) = cursor.at.as_ref().zip(cursor.key.as_ref()) {
        q.and_where(
            Expr::tuple([Expr::col(("r", "starts_at")), Expr::col(("r", "id"))]).lt(Expr::tuple([
                Expr::val(at.clone()).cast_as("text").cast_as("timestamptz"),
                uuid(key),
            ])),
        );
    }
    let (sql, args) = statement(
        q.order_by(("r", "starts_at"), Order::Desc)
            .order_by(("r", "id"), Order::Desc)
            .limit(cursor.limit as u64 + 1),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn actor(db: &mut PgConnection) -> Result<Option<(bool, bool)>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["manager", "client"])
            .from(("private", "evidence_actor")),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

fn invoice_query(keys: &[&str]) -> SelectStatement {
    Query::select()
        .expr_as(text("claim_id"), "claim_id")
        .expr_as(text("id"), "id")
        .column("interim")
        .expr_as(text("created_at"), "created_at")
        .from(("private", "evidence_invoice_items"))
        .and_where(uuid_set("claim_id", keys))
        .take()
}

// Use exactly the same SQLx binder for the installed reader and the caller.
// Empty and nonempty key lists both bind one array.
pub(crate) fn invoice_signatures() -> &'static [&'static str] {
    static SQL: LazyLock<String> = LazyLock::new(|| statement(&invoice_query(&[])).0.0);
    static LIST: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    &LIST[..]
}
#[cfg(test)]
#[test]
fn reader_accepts_the_exact_invoice_lookup() {
    let (sql, _) = statement(&invoice_query(&["a", "b"]));
    assert_eq!(invoice_signatures(), [sql.0.as_str()]);
}
pub(super) async fn visit_invoices(
    db: &mut PgConnection,
    keys: &[&str],
    mut visit: impl FnMut(PgRow) -> Result<()>,
) -> Result<()> {
    let (sql, args) = statement(&invoice_query(keys));
    let mut rows = sqlx::query_with(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        visit(row?)?;
    }
    Ok(())
}

pub(super) async fn submissions(db: &mut PgConnection, key: &str) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    for column in [
        "id",
        "actual_start",
        "actual_end",
        "scheduled_start",
        "scheduled_end",
        "created_at",
    ] {
        q.expr_as(text(column), column);
    }
    let (sql, args) = statement(
        q.columns(["revision", "outcome", "notes", "correction_reason"])
            .expr_as(Expr::col("time_zone"), "submission_zone")
            .from(("private", "evidence_submissions"))
            .and_where(Expr::col("session_id").eq(uuid(key)))
            .order_by("revision", Order::Desc)
            .limit(LIMIT as u64),
    );
    bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn events(db: &mut PgConnection, key: &str) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("submission_id"), "submission_id")
            .column("action")
            .expr_as(text("created_at"), "created_at")
            .column("note")
            .from(("private", "evidence_events"))
            .and_where(Expr::col("session_id").eq(uuid(key)))
            .order_by(("evidence_events", "created_at"), Order::Asc)
            .order_by(("evidence_events", "id"), Order::Asc)
            .limit(LIMIT as u64),
    );
    bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}
