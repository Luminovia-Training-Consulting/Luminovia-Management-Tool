//! Shared projection builders for the runtime, page cache and reader installer.
use super::{MAX_PAYMENTS, PgConnection, PgRow, ReadError, Scope, bounded};
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, JoinType, PostgresQueryBuilder, Query, SelectStatement};
use std::sync::LazyLock;

fn projection(scope: Scope, ids: &[impl AsRef<str>], limit: u64) -> SelectStatement {
    let source = match scope {
        Scope::Training => ("private", "training_paper_versions"),
        Scope::Student => ("private", "timed_student_versions"),
        Scope::Submission => ("private", "assessment_paper_versions"),
        Scope::Alert => ("portal_alerts", "training_paper_versions"),
    };
    Query::select()
        .expr_as(text("run_id"), "run_id")
        .expr_as(text("run_id"), "batch_id")
        .expr_as(text("document_id"), "document_id")
        .columns([
            "revision",
            "removed",
            "deleted",
            "scan_status",
            "hashed",
            "media_type",
        ])
        .from(source)
        .and_where(uuid_set("run_id", ids))
        .limit(limit)
        .to_owned()
}

pub(in crate::invoice_repository) async fn rows(
    db: &mut PgConnection,
    scope: Scope,
    ids: &[impl AsRef<str>],
    limit: u64,
) -> Result<Vec<PgRow>, ReadError> {
    let (sql, args) = statement(&projection(scope, ids, limit));
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn worker(db: &mut PgConnection) -> Result<Vec<PgRow>, ReadError> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("run_id"), "run_id")
            .expr_as(text("document_id"), "document_id")
            .expr_as(text("paper_id"), "paper_id")
            .columns([
                "revision",
                "removed",
                "deleted",
                "scan_status",
                "hashed",
                "media_type",
            ])
            .from(("private", "learning_worker_paper_versions"))
            .limit(MAX_PAYMENTS as u64 + 1),
    );
    bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}

// The course lock protects both the settings and candidates. Preserve runs
// that have no matching paper yet.
fn timed_projection(run: &str) -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("r", "id")).cast_as("text"), "run_id")
        .columns([("r", "written"), ("r", "timed"), ("r", "required")])
        .expr_as(
            Expr::col(("p", "document_id")).cast_as("text"),
            "document_id",
        )
        .columns([
            ("p", "revision"),
            ("p", "removed"),
            ("p", "deleted"),
            ("p", "scan_status"),
            ("p", "hashed"),
            ("p", "media_type"),
        ])
        .from_as(("private", "timed_preparation_v2"), "r")
        .join_as(
            JoinType::LeftJoin,
            ("private", "timed_paper_versions"),
            "p",
            Expr::col(("p", "run_id")).equals(("r", "id")),
        )
        .and_where(Expr::col(("r", "id")).eq(uuid(run)))
        .limit(MAX_PAYMENTS as u64 + 1)
        .to_owned()
}
pub(super) async fn timed(db: &mut PgConnection, run: &str) -> Result<Vec<PgRow>, ReadError> {
    let (sql, args) = statement(&timed_projection(run));
    bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(in crate::invoice_repository) fn allowed(name: &str) -> &'static [&'static str] {
    static SQL: LazyLock<[String; 4]> = LazyLock::new(|| {
        let render = |scope| projection(scope, &[""], 1).build(PostgresQueryBuilder).0;
        [
            render(Scope::Training),
            render(Scope::Student),
            render(Scope::Submission),
            timed_projection("").build(PostgresQueryBuilder).0,
        ]
    });
    static LIST: LazyLock<[&str; 4]> = LazyLock::new(|| [&SQL[0], &SQL[1], &SQL[2], &SQL[3]]);
    match name {
        "training_paper_versions" => &LIST[0..1],
        "timed_student_versions" => &LIST[1..2],
        "assessment_paper_versions" => &LIST[2..3],
        "timed_paper_versions" => &LIST[3..4],
        _ => &[],
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cache_and_single_run_share_the_installed_statement() {
        for (name, scope) in [
            ("training_paper_versions", Scope::Training),
            ("timed_student_versions", Scope::Student),
            ("assessment_paper_versions", Scope::Submission),
        ] {
            let (sql, _) = statement(&projection(scope, &["run1", "run2"], 4097));
            assert_eq!(allowed(name), [sql.0.as_str()]);
            assert!(!sql.0.contains("run1"));
        }
        let (sql, _) = statement(&timed_projection("run"));
        assert_eq!(allowed("timed_paper_versions"), [sql.0.as_str()]);
        assert!(allowed("unknown").is_empty());
    }
}
