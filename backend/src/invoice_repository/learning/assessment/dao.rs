use crate::invoice_repository::{
    MAX_PAYMENTS, ReadError,
    amendments::{self, Versions},
    builder::{statement, text, uuid_set},
};
use futures_core::stream::BoxStream;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};
use sqlx::PgConnection;
use std::sync::LazyLock;

#[derive(Clone, Copy)]
pub(super) enum History {
    Grade,
    Review,
}
impl History {
    fn columns(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Grade => ("learning_grade_history", "user_id", "revision"),
            Self::Review => ("learning_submission_history", "attempt_id", "version"),
        }
    }
    fn metadata(self, ids: &[String]) -> SelectStatement {
        let (view, key, rev) = self.columns();
        Query::select()
            .expr(text("run_id"))
            .expr(text(key))
            .column(rev)
            .from(("private", view))
            .and_where(uuid_set("run_id", ids))
            .take()
    }
    pub(super) fn versions<'a>(
        self,
        db: &'a mut PgConnection,
        ids: &[String],
    ) -> BoxStream<'a, Result<(String, String, Option<i32>), sqlx::Error>> {
        let (sql, args) = statement(&self.metadata(ids));
        sqlx::query_as_with(sql, args).fetch(db)
    }
    fn selected(
        self,
        runs: Vec<String>,
        keys: Vec<String>,
        versions: Vec<Option<i32>>,
    ) -> SelectStatement {
        let (view, key, rev) = self.columns();
        let mut picked = selection(runs, versions);
        picked.expr_as(identifiers(keys), "item");
        let present = Expr::col(("p", "present"));
        let same = Expr::col(("h", rev))
            .equals(("p", "rev"))
            .and(present.clone());
        let matched = match self {
            Self::Grade => same,
            Self::Review => same.or(Expr::col(("h", rev)).is_null().and(present.not())),
        };
        let mut q = Query::select()
            .expr(text("run_id"))
            .from_as(("private", view), "h")
            .join_subquery(
                JoinType::InnerJoin,
                picked,
                "p",
                Expr::col(("h", "run_id"))
                    .equals(("p", "course"))
                    .and(Expr::col(("h", key)).equals(("p", "item")))
                    .and(matched),
            )
            .limit(MAX_PAYMENTS as u64 + 1)
            .take();
        match self {
            Self::Grade => q.column("grade_percent"),
            Self::Review => q.expr(text("user_id")).expr(text("state")),
        };
        q
    }
}
fn identifiers(ids: Vec<String>) -> Expr {
    Func::cust("unnest")
        .arg(Expr::val(ids).cast_as("text[]").cast_as("uuid[]"))
        .into()
}
// The binder cannot encode nullable integer arrays. A validity bitmap keeps
// missing reviews distinct from a genuine zero revision without a sentinel.
fn selection(runs: Vec<String>, versions: Vec<Option<i32>>) -> SelectStatement {
    let (values, present): (Vec<i32>, Vec<bool>) = versions
        .into_iter()
        .map(|v| (v.unwrap_or_default(), v.is_some()))
        .unzip();
    Query::select()
        .expr_as(identifiers(runs), "course")
        .expr_as(
            Func::cust("unnest").arg(Expr::val(values).cast_as("integer[]")),
            "rev",
        )
        .expr_as(
            Func::cust("unnest").arg(Expr::val(present).cast_as("boolean[]")),
            "present",
        )
        .take()
}
pub(super) async fn grades(
    db: &mut PgConnection,
    runs: Vec<String>,
    keys: Vec<String>,
    versions: Vec<Option<i32>>,
) -> Result<Vec<(String, Option<i32>)>, sqlx::Error> {
    let (sql, args) = statement(&History::Grade.selected(runs, keys, versions));
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn submissions(
    db: &mut PgConnection,
    runs: Vec<String>,
    keys: Vec<String>,
    versions: Vec<Option<i32>>,
) -> Result<Vec<(String, String, Option<String>)>, sqlx::Error> {
    let (sql, args) = statement(&History::Review.selected(runs, keys, versions));
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
fn pin_query(ids: &[String]) -> SelectStatement {
    Query::select()
        .expr(text("run_id"))
        .column("revision")
        .from(("private", "learning_pin_numbers"))
        .and_where(uuid_set("run_id", ids))
        .limit(MAX_PAYMENTS as u64 + 1)
        .take()
}
pub(super) async fn pins(db: &mut PgConnection, ids: &[String]) -> Result<Versions, ReadError> {
    let (sql, args) = statement(&pin_query(ids));
    amendments::reduce(db, sqlx::query_with(sql, args), ids.len()).await
}
fn decisions_query(runs: Vec<String>, versions: Vec<Option<i32>>) -> SelectStatement {
    Query::select()
        .expr(text("run_id"))
        .expr(text("user_id"))
        .expr(text("competency_id"))
        .from_as(("private", "learning_pinned_decisions"), "d")
        .join_subquery(
            JoinType::InnerJoin,
            selection(runs, versions),
            "p",
            Expr::col(("d", "run_id"))
                .equals(("p", "course"))
                .and(Expr::col(("d", "revision")).equals(("p", "rev")))
                .and(Expr::col(("p", "present"))),
        )
        .limit(MAX_PAYMENTS as u64 + 1)
        .take()
}
pub(super) async fn decisions(
    db: &mut PgConnection,
    runs: Vec<String>,
    versions: Vec<Option<i32>>,
) -> Result<Vec<(String, String, String)>, sqlx::Error> {
    let (sql, args) = statement(&decisions_query(runs, versions));
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(in crate::invoice_repository) fn allowed(name: &str) -> &'static [&'static str] {
    static SQL: LazyLock<[String; 6]> = LazyLock::new(|| {
        [
            History::Grade.metadata(&[]),
            History::Grade.selected(vec![], vec![], vec![]),
            History::Review.metadata(&[]),
            History::Review.selected(vec![], vec![], vec![]),
            pin_query(&[]),
            decisions_query(vec![], vec![]),
        ]
        .map(|q| statement(&q).0.0)
    });
    static LIST: LazyLock<[&str; 12]> = LazyLock::new(|| {
        [
            super::GRADE_VERSIONS,
            super::GRADES,
            &SQL[0],
            &SQL[1],
            super::REVIEW_VERSIONS,
            super::SUBMISSIONS,
            &SQL[2],
            &SQL[3],
            super::PINS,
            &SQL[4],
            super::DECISIONS,
            &SQL[5],
        ]
    });
    match name {
        "learning_grade_history" => &LIST[0..4],
        "learning_submission_history" => &LIST[4..8],
        "learning_pin_numbers" => &LIST[8..10],
        "learning_pinned_decisions" => &LIST[10..12],
        _ => &[],
    }
}
