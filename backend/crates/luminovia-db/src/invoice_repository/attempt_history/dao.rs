use super::{MAX_PAYMENTS, Scope};
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use futures_core::stream::BoxStream;
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement};
use sqlx::{PgConnection, postgres::PgRow};
use std::sync::LazyLock;
type Record = (String, i32, String, Option<i32>);
fn metadata(scope: Scope<'_>) -> SelectStatement {
    let mut q = Query::select()
        .expr(text("id"))
        .column("attempt_no")
        .expr(text("attempt_id"))
        .column("version")
        .take();
    match scope {
        Scope::Grade(ids) => q
            .from(("private", "grading_attempt_history"))
            .and_where(uuid_set("id", ids)),
        Scope::Path(id) => q
            .from(("private", "paths_attempt_history"))
            .and_where(match id {
                Some(id) => Expr::col("id").eq(uuid(id)),
                None => Expr::col("published_version").is_not_null(),
            }),
    };
    q
}
pub(super) fn records<'a>(
    db: &'a mut PgConnection,
    scope: Scope<'_>,
) -> BoxStream<'a, Result<Record, sqlx::Error>> {
    let (sql, args) = statement(&metadata(scope));
    sqlx::query_as_with(sql, args).fetch(db)
}
fn selected(grading: bool, attempts: Vec<String>, versions: Vec<Option<i32>>) -> SelectStatement {
    let (numbers, present): (Vec<i32>, Vec<bool>) = versions
        .into_iter()
        .map(|v| (v.unwrap_or_default(), v.is_some()))
        .unzip();
    let picked = Query::select()
        .expr_as(
            Func::cust("unnest").arg(Expr::val(attempts).cast_as("text[]").cast_as("uuid[]")),
            "attempt",
        )
        .expr_as(
            Func::cust("unnest").arg(Expr::val(numbers).cast_as("integer[]")),
            "rev",
        )
        .expr_as(
            Func::cust("unnest").arg(Expr::val(present).cast_as("boolean[]")),
            "present",
        )
        .take();
    let mut q = Query::select().expr_as(text("id"), "id").take();
    let mut version = Expr::col(("a", "version"))
        .equals(("p", "rev"))
        .and(Expr::col(("p", "present")));
    if grading {
        version = version.or(Expr::col(("a", "version"))
            .is_null()
            .and(Expr::col(("p", "present")).not()));
        q.expr_as(text("attempt_id"), "attempt_id")
            .expr_as(
                Expr::col("assignment_version").cast_as("integer"),
                "assignment_version",
            )
            .expr_as(text("team_rubric"), "team_rubric")
            .expr_as(text("rubric"), "rubric")
            .expr_as(Expr::col("version").cast_as("integer"), "version")
            .expr_as(text("state"), "state")
            .expr_as(text("scores"), "scores")
            .from_as(("private", "grading_attempt_history"), "a");
    } else {
        q.column("title")
            .expr_as(text("attempt_id"), "attempt_id")
            .expr_as(Expr::col("version").cast_as("integer"), "version")
            .expr_as(text("scores"), "scores")
            .expr_as(text("team_rubric"), "team_rubric")
            .expr_as(text("rubric"), "rubric")
            .from_as(("private", "paths_attempt_history"), "a")
            .and_where(Expr::col("state").eq("released"))
            .order_by("title", Order::Asc)
            .order_by(("a", "id"), Order::Asc);
    }
    q.join_subquery(
        JoinType::InnerJoin,
        picked,
        "p",
        Expr::col(("a", "attempt_id"))
            .equals(("p", "attempt"))
            .and(version),
    )
    .limit(MAX_PAYMENTS as u64 + 1)
    .take()
}
pub(super) async fn details(
    db: &mut PgConnection,
    grading: bool,
    attempts: Vec<String>,
    versions: Vec<Option<i32>>,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(&selected(grading, attempts, versions));
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(in crate::invoice_repository) fn signatures(view: &str) -> &'static [&'static str] {
    static SQL: LazyLock<[String; 5]> = LazyLock::new(|| {
        [
            metadata(Scope::Grade(&[])),
            selected(true, vec![], vec![]),
            metadata(Scope::Path(None)),
            metadata(Scope::Path(Some(""))),
            selected(false, vec![], vec![]),
        ]
        .map(|q| statement(&q).0.0)
    });
    static LIST: LazyLock<[&str; 5]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
    match view {
        "grading_attempt_history" => &LIST[..2],
        "paths_attempt_history" => &LIST[2..],
        _ => &[],
    }
}

#[test]
fn reader_accepts_only_bound_queries_for_its_attempt_scope() {
    use crate::invoice_repository::revision_statements;
    let grades = revision_statements("grading_attempt_history");
    let paths = revision_statements("paths_attempt_history");
    assert_eq!((grades.len(), paths.len()), (2, 3));
    let attempt = "00000000-0000-4000-8000-000000000001";
    let ids = vec![attempt.to_owned()];
    for (grading, query) in [
        (true, metadata(Scope::Grade(&ids))),
        (true, selected(true, ids.clone(), vec![None])),
        (false, metadata(Scope::Path(None))),
        (false, metadata(Scope::Path(Some(attempt)))),
        (false, selected(false, ids.clone(), vec![Some(3)])),
    ] {
        let sql = statement(&query).0.0;
        assert!(!sql.contains(attempt));
        assert_eq!(grades.contains(&sql.as_str()), grading);
        assert_eq!(paths.contains(&sql.as_str()), !grading);
    }
}
