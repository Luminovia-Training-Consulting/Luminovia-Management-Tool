use crate::{commands::uid, reader_scope::grant};
use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement, UnionType};

fn event(
    source: &'static str,
    id: Expr,
    run: Expr,
    related: Option<Expr>,
    flag: Option<Expr>,
    title: Option<Expr>,
) -> SelectStatement {
    let null = |ty: &'static str| Expr::val(None::<String>).cast_as(ty);
    Query::select()
        .expr_as(Expr::val(source), "source")
        .expr_as(id, "id")
        .expr_as(run, "run_id")
        .expr_as(related.unwrap_or_else(|| null("uuid")), "related")
        .expr_as(flag.unwrap_or_else(|| null("boolean")), "flag")
        .expr_as(title.unwrap_or_else(|| null("text")), "title")
        .take()
}
pub(super) fn all() -> SelectStatement {
    let mut attendance = event(
        "attendance",
        Expr::col(("s", "id")),
        Expr::col(("s", "course_run_id")),
        None,
        None,
        None,
    );
    attendance
        .from_as(("public", "course_sessions"), "s")
        .join_as(
            InnerJoin,
            ("private", "course_attendance"),
            "a",
            Expr::col(("a", "session_id"))
                .equals(("s", "id"))
                .and(Expr::col(("a", "user_id")).eq(uid())),
        );
    let quiz = event(
        "quiz",
        Expr::col(("q", "run_id")),
        Expr::col(("q", "run_id")),
        None,
        None,
        None,
    )
    .from_as(("private", "course_quizzes"), "q")
    .join_as(
        InnerJoin,
        ("private", "course_quiz_versions"),
        "v",
        Expr::col(("v", "run_id"))
            .equals(("q", "run_id"))
            .and(Expr::col(("v", "version")).equals(("q", "version")))
            .and(Expr::col(("v", "published"))),
    )
    .take();
    let source = |kind: &'static str, table: &'static str, related, flag, title| {
        event(
            kind,
            Expr::col("id"),
            Expr::col("run_id"),
            related,
            flag,
            title,
        )
        .from(("private", table))
        .take()
    };
    for branch in [
        source(
            "completion",
            "course_completion_records",
            None,
            Some(Expr::col("revoked_at").is_null()),
            None,
        )
        .and_where(Expr::col("user_id").eq(uid()))
        .take(),
        quiz,
        source(
            "preparation",
            "course_preparation_items",
            None,
            Some(Expr::col("client_visible")),
            None,
        ),
        source(
            "question",
            "course_questions",
            None,
            Some(Expr::col("author_id").eq(uid())),
            None,
        ),
        source(
            "assignment",
            "notice_assignments",
            None,
            None,
            Some(Expr::col("title")),
        ),
        source(
            "feedback",
            "notice_feedback",
            Some(Expr::col("assignment_id")),
            None,
            None,
        ),
        source(
            "file",
            "notice_course_files",
            None,
            Some(Expr::col("category").eq("material")),
            None,
        ),
    ] {
        attendance.union(UnionType::All, branch);
    }
    attendance
}

pub(super) fn visible() -> SelectStatement {
    let receipt = Query::select()
        .expr(1)
        .from_as(("private", "notice_items"), "n")
        .and_where(Expr::col(("n", "resource_id")).equals(("e", "id")))
        .take();
    Query::select()
        .columns(["source", "id", "run_id", "related", "flag", "title"].map(|field| ("e", field)))
        .from_as(("private", "notice_course_events"), "e")
        .join_as(
            InnerJoin,
            ("private", "notice_runs"),
            "r",
            Expr::col(("r", "id")).equals(("e", "run_id")),
        )
        .and_where(Expr::exists(receipt))
        .take()
}
pub(super) fn start() -> SelectStatement {
    Query::select()
        .columns([("n", "id"), ("t", "title")])
        .expr_as(Expr::col(("r", "id")), "run_id")
        .from_as(("private", "notice_items"), "n")
        .join_as(
            InnerJoin,
            ("private", "course_start_alerts"),
            "a",
            Expr::col(("a", "id"))
                .equals(("n", "resource_id"))
                .and(Expr::col(("a", "stage")).equals(("n", "kind"))),
        )
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id"))
                .equals(("a", "course_run_id"))
                .and(Expr::col(("r", "archived_at")).is_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .and_where(grant("courses.manage"))
        .take()
}
#[test]
fn eight_sources_require_both_visible_run_and_receipt() {
    use sea_query::PostgresQueryBuilder;
    assert_eq!(
        all()
            .to_string(PostgresQueryBuilder)
            .matches("UNION ALL")
            .count(),
        7
    );
    let sql = visible().to_string(PostgresQueryBuilder);
    assert!(sql.contains("notice_runs") && sql.contains("notice_items"));
}
