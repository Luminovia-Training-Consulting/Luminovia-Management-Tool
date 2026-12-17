//! Aggregate closeout facts for completion and activity reporting.
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType, WithClause,
};

pub(super) fn progress_closeout_facts() -> SelectStatement {
    let scope = Query::select()
        .column("id")
        .from(("private", "progress_context"))
        .and_where(
            Expr::col("route").is_in(["/rpc/course_closeout", "/rpc/confirm_course_closeout"]),
        )
        .take();
    let members = Query::select()
        .columns([("m", "user_id"), ("m", "name")])
        .expr_as(Expr::col(("c", "id")), "run_id")
        .from_as("scope", "c")
        .join_as(
            JoinType::CrossJoin,
            ("private", "progress_members"),
            "m",
            Expr::val(true),
        )
        .take();
    let quiz = Query::select()
        .columns([("q", "run_id"), ("q", "version")])
        .from_as("scope", "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_quizzes"),
            "q",
            Expr::col(("q", "run_id")).equals(("c", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_quiz_versions"),
            "v",
            Expr::col(("v", "run_id"))
                .equals(("q", "run_id"))
                .and(Expr::col(("v", "version")).equals(("q", "version"))),
        )
        .and_where(Expr::col(("v", "published")))
        .take();
    let null_uuid = Expr::val(Option::<String>::None).cast_as("uuid");
    let null_text = Expr::val(Option::<String>::None).cast_as("text");
    let mut result = Query::select()
        .expr_as(Expr::val("person").cast_as("text"), "kind")
        .columns([("m", "user_id"), ("m", "name")])
        .from_as("members", "m")
        .take();
    result.union(
        UnionType::All,
        Query::select()
            .expr(Expr::val("exam").cast_as("text"))
            .expr(null_uuid.clone())
            .expr(null_text.clone())
            .from_as("scope", "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_timed_exams"),
                "e",
                Expr::col(("e", "run_id")).equals(("c", "id")),
            )
            .take(),
    );
    result.union(
        UnionType::All,
        Query::select()
            .expr(Expr::val("scored").cast_as("text"))
            .column(("m", "user_id"))
            .expr(null_text.clone())
            .from_as("members", "m")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_exam_results"),
                "e",
                Expr::col(("e", "run_id"))
                    .equals(("m", "run_id"))
                    .and(Expr::col(("e", "participant_id")).equals(("m", "user_id"))),
            )
            .and_where(Expr::col(("e", "score")).is_not_null())
            .take(),
    );
    result.union(
        UnionType::All,
        Query::select()
            .expr(Expr::val("quiz").cast_as("text"))
            .expr(null_uuid.clone())
            .expr(null_text.clone())
            .from_as("quiz", "q")
            .take(),
    );
    result.union(
        UnionType::All,
        Query::select()
            .expr(Expr::val("attempted").cast_as("text"))
            .column(("m", "user_id"))
            .expr(null_text.clone())
            .from_as("members", "m")
            .join_as(
                JoinType::InnerJoin,
                "quiz",
                "q",
                Expr::col(("q", "run_id")).equals(("m", "run_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_quiz_attempts"),
                "a",
                Expr::col(("a", "run_id")).equals(("q", "run_id")).and(
                    Expr::col(("a", "user_id"))
                        .equals(("m", "user_id"))
                        .and(Expr::col(("a", "quiz_version")).equals(("q", "version"))),
                ),
            )
            .distinct()
            .take(),
    );
    result.union(
        UnionType::All,
        Query::select()
            .expr(Expr::val("submissions").cast_as("text"))
            .expr(null_uuid.clone())
            .expr(null_text.clone())
            .from_as("scope", "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_submission_settings"),
                "x",
                Expr::col(("x", "run_id")).equals(("c", "id")),
            )
            .and_where(Expr::col(("x", "enabled")))
            .take(),
    );
    result.union(
        UnionType::All,
        Query::select()
            .expr(Expr::val("submitted").cast_as("text"))
            .column(("m", "user_id"))
            .expr(null_text)
            .from_as("members", "m")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_submissions"),
                "s",
                Expr::col(("s", "run_id")).equals(("m", "run_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id"))
                    .equals(("s", "version_id"))
                    .and(Expr::col(("v", "status")).eq("clean")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("v", "document_id"))
                    .and(Expr::col(("d", "deleted_at")).is_null())
                    .and(Expr::col(("d", "owner_id")).equals(("m", "user_id"))),
            )
            .and_where(Expr::col(("s", "withdrawn_at")).is_null())
            .and_where(Expr::col(("s", "is_exam")).eq(false))
            .distinct()
            .take(),
    );
    let cte = |name, query| {
        CommonTableExpression::new()
            .table_name(name)
            .query(query)
            .to_owned()
    };
    result
        .with_cte(
            WithClause::new()
                .cte(cte("scope", scope))
                .cte(cte("members", members))
                .cte(cte("quiz", quiz))
                .to_owned(),
        )
        .take()
}
