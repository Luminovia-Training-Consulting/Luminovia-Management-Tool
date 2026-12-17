//! Assignment, review, and exam version pins for learning scan windows.
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType, WithClause,
};

pub(super) fn statement() -> SelectStatement {
    let target = Query::select()
        .columns([
            ("w", "actor"),
            ("w", "run_id"),
            ("w", "assignment_id"),
            ("w", "is_exam"),
        ])
        .expr_as(Expr::col(("g", "id")), "team")
        .from_as(("private", "learning_worker_facts"), "w")
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_assignment_team_members"),
            "m",
            Expr::col(("m", "assignment_id"))
                .equals(("w", "assignment_id"))
                .and(Expr::col(("m", "user_id")).equals(("w", "actor"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_assignment_teams"),
            "g",
            Expr::col(("g", "id")).equals(("m", "team_id")),
        )
        .and_where(Expr::col(("w", "kind")).eq("participant_submission"))
        .and_where(Expr::col(("w", "premium")))
        .and_where(Expr::col(("w", "verified")))
        .and_where(Expr::col(("w", "learner")))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "course_submissions"), "t")
                .and_where(Expr::col(("t", "version_id")).equals(("w", "version_id")))
                .and_where(Expr::col(("t", "withdrawn_at")).is_null())
                .take(),
        ))
        .take();
    let null_uuid = Expr::val(Option::<String>::None).cast_as("uuid");
    let null_int = Expr::val(Option::<i32>::None).cast_as("integer");
    let mut q = Query::select()
        .expr_as(Expr::val("extension").cast_as("text"), "kind")
        .expr_as(Expr::col(("x", "version")), "revision")
        .expr_as(null_uuid.clone(), "attempt_id")
        .expr_as(null_int.clone(), "review")
        .from_as("target", "w")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_assignment_extensions"),
            "x",
            Expr::col(("x", "assignment_id"))
                .equals(("w", "assignment_id"))
                .and(Expr::col(("x", "user_id")).equals(("w", "actor"))),
        )
        .take();
    q.union(
        UnionType::All,
        Query::select()
            .expr(Expr::val("attempt").cast_as("text"))
            .expr(Expr::col(("t", "attempt_no")))
            .expr(Expr::col(("t", "id")))
            .expr(Expr::col(("r", "version")))
            .from_as("target", "w")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_assignment_attempts"),
                "t",
                Expr::col(("t", "assignment_id"))
                    .equals(("w", "assignment_id"))
                    .and(
                        Expr::col(("t", "team_id"))
                            .equals(("w", "team"))
                            .or(Expr::col(("w", "team"))
                                .is_null()
                                .and(Expr::col(("t", "team_id")).is_null())
                                .and(Expr::col(("t", "user_id")).equals(("w", "actor")))),
                    ),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_assignment_reviews"),
                "r",
                Expr::col(("r", "attempt_id"))
                    .equals(("t", "id"))
                    .and(Expr::col(("r", "state")).ne("draft")),
            )
            .take(),
    );
    q.union(
        UnionType::All,
        Query::select()
            .expr(Expr::val("allowance").cast_as("text"))
            .expr(Expr::col(("x", "revision")))
            .expr(null_uuid)
            .expr(null_int)
            .from_as("target", "w")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_exam_time_revisions"),
                "x",
                Expr::col(("x", "run_id"))
                    .equals(("w", "run_id"))
                    .and(Expr::col(("x", "participant_id")).equals(("w", "actor"))),
            )
            .and_where(Expr::col(("w", "is_exam")).and(Expr::col(("w", "assignment_id")).is_null()))
            .take(),
    );
    let cte = CommonTableExpression::new()
        .table_name("target")
        .query(target)
        .to_owned();
    q.with_cte(WithClause::new().cte(cte).to_owned()).take()
}
