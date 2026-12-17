//! Only scope-bound revision facts cross the reader boundary. Retain removed
//! and unclean revisions so Rust cannot resurrect an older exam by accident.
use sea_query::{Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query, SelectStatement};
use std::sync::LazyLock;

// The maintenance binary only installs Alerts. The reader installs all scopes.
#[allow(dead_code)]
#[derive(Clone, Copy)]
pub(crate) enum Scope {
    Alerts,
    Readiness,
    Preparation,
    Learner,
    Assessment,
    Worker,
}

pub(crate) fn versions(scope: Scope) -> SelectStatement {
    let mut query = Query::select();
    query.expr_as(Expr::col(("r", "id")), "run_id");
    match scope {
        Scope::Worker => {
            let window = Query::select()
                .expr_as(Expr::col("run_id"), "id")
                .from(("private", "learning_worker_window"))
                .and_where(Expr::col("is_exam"))
                .and_where(Expr::col("assignment_id").is_null())
                .take();
            query
                .from_subquery(window, "r")
                .expr_as(Expr::col(("x", "id")), "paper_id");
        }
        Scope::Alerts => {
            query.from_as(("portal_alerts", "target"), "r");
        }
        Scope::Readiness => {
            query.from_as(("private", "readiness_runs"), "r");
        }
        Scope::Preparation => {
            query.from_as(("private", "timed_preparation_v2"), "r");
        }
        Scope::Learner => {
            query
                .from_as(("private", "timed_scope"), "r")
                .and_where(Expr::col(("r", "route")).eq("/rpc/course_exam_state"));
        }
        Scope::Assessment => {
            let path: Expr = Func::cust("pg_catalog.current_setting")
                .arg("request.path")
                .arg(true)
                .into();
            let submitted = Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "upload_exam_submitted"), "u")
                .and_where(Expr::col(("u", "run_id")).equals(("r", "id")))
                .take();
            query
                .from_as(("private", "assessment_course"), "r")
                .and_where(path.is_in([
                    "/rpc/submit_course_exam",
                    "/rpc/reserve_course_exam_submission",
                ]))
                .and_where(Expr::exists(submitted).not());
        }
    }
    if matches!(scope, Scope::Assessment | Scope::Learner) {
        let fenced = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "learning_file_fences"), "f")
            .and_where(Expr::col(("f", "id")).equals(("d", "id")))
            .take();
        query
            .and_where(Expr::col(("r", "learner")))
            .and_where(Expr::col(("d", "deleted_at")).is_null())
            .and_where(Expr::exists(fenced).not());
    }
    query
        .column(("v", "document_id"))
        .expr_as(Expr::col(("v", "version")).cast_as("bigint"), "revision")
        .expr_as(Expr::col(("x", "removed_at")).is_not_null(), "removed")
        .expr_as(Expr::col(("d", "deleted_at")).is_not_null(), "deleted")
        .expr_as(Expr::col(("v", "status")).cast_as("text"), "scan_status")
        .expr_as(Expr::col(("v", "sha256")).is_not_null(), "hashed")
        .expr_as(Expr::col(("v", "mime_type")).cast_as("text"), "media_type")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_exam_documents"),
            "x",
            Expr::col(("x", "run_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("x", "version_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id")).equals(("v", "document_id")),
        )
        .and_where(Expr::col(("x", "audience")).eq("students"))
        .take()
}

pub(crate) static ALERT_PAPERS: LazyLock<String> =
    LazyLock::new(|| versions(Scope::Alerts).to_string(PostgresQueryBuilder));

pub(crate) static ALERT_SETTINGS: LazyLock<String> = LazyLock::new(|| {
    crate::training_dao::Scope::Alerts
        .exam_settings()
        .to_string(PostgresQueryBuilder)
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_worker_receives_the_extra_paper_key() {
        for scope in [
            Scope::Alerts,
            Scope::Readiness,
            Scope::Preparation,
            Scope::Learner,
            Scope::Assessment,
            Scope::Worker,
        ] {
            let sql = versions(scope).to_string(PostgresQueryBuilder);
            assert!(sql.contains(r#""x"."audience" = 'students'"#));
            assert_eq!(
                sql.contains(r#"AS "paper_id""#),
                matches!(scope, Scope::Worker)
            );
            assert!(sql.contains(r#""v"."sha256" IS NOT NULL AS "hashed""#));
            assert!(sql.contains(r#""x"."removed_at" IS NOT NULL AS "removed""#));
            assert!(!sql.contains("object_path") && !sql.contains("original_name"));
        }
    }

    #[test]
    fn learner_and_submission_permissions_are_distinct() {
        let learner = versions(Scope::Learner).to_string(PostgresQueryBuilder);
        let submission = versions(Scope::Assessment).to_string(PostgresQueryBuilder);
        for query in [&learner, &submission] {
            assert!(query.contains(r#""r"."learner""#));
            assert!(query.contains(r#""d"."deleted_at" IS NULL"#));
            assert!(query.contains(r#"NOT EXISTS(SELECT 1 FROM "private"."learning_file_fences""#));
        }
        assert!(learner.contains("/rpc/course_exam_state"));
        assert!(!learner.contains("/rpc/submit_course_exam"));
        assert!(submission.contains("/rpc/submit_course_exam"));
        assert!(submission.contains("/rpc/reserve_course_exam_submission"));
        assert!(!submission.contains("/rpc/course_exam_state"));
        assert!(
            submission.contains(r#"NOT EXISTS(SELECT 1 FROM "private"."upload_exam_submitted""#)
        );
    }
}
