use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

pub(super) fn learning_notice_workspace_facts() -> SelectStatement {
    let mut prep = Query::select()
        .expr_as(Expr::val(None::<String>).cast_as("uuid"), "only_user")
        .expr_as(Expr::val(true), "staff")
        .expr_as(Expr::col(("p", "client_visible")), "clients")
        .expr_as(Expr::val(false), "learners")
        .from_as(("private", "course_preparation_items"), "p")
        .and_where(Expr::col(("a", "kind")).eq("course_preparation_updated"))
        .and_where(Expr::col(("p", "run_id")).equals(("a", "run_id")))
        .and_where(Expr::col(("p", "id")).equals(("a", "resource_id")))
        .and_where(Expr::col(("p", "id")).equals(("a", "row_id")))
        .and_where(Expr::col(("p", "updated_by")).equals(("a", "actor")))
        .take();
    let question = Query::select()
        .expr(Expr::case(
            Expr::col(("a", "kind")).eq("course_answer"),
            Expr::col(("q", "author_id")),
        ))
        .expr(Expr::col(("a", "kind")).eq("course_question"))
        .expr(Expr::val(false))
        .expr(Expr::val(false))
        .from_as(("private", "course_questions"), "q")
        .and_where(Expr::col(("a", "kind")).is_in(["course_question", "course_answer"]))
        .and_where(Expr::col(("q", "run_id")).equals(("a", "run_id")))
        .and_where(Expr::col(("q", "id")).equals(("a", "resource_id")))
        .and_where(
            Expr::col(("a", "kind"))
                .eq("course_question")
                .and(Expr::col(("q", "author_id")).equals(("a", "actor")))
                .or(Expr::col(("a", "kind"))
                    .eq("course_answer")
                    .and(Expr::col(("q", "id")).equals(("a", "row_id")))
                    .and(Expr::col(("q", "answered_by")).equals(("a", "actor")))),
        )
        .take();
    let resource = Query::select()
        .expr(Expr::val(None::<String>))
        .expr(Expr::val(true))
        .expr(Expr::col(("r", "audience")).is_in(["client", "all"]))
        .expr(Expr::col(("r", "audience")).is_in(["participants", "all"]))
        .from_as(("private", "course_resources"), "r")
        .and_where(Expr::col(("a", "kind")).eq("course_resource_shared"))
        .and_where(Expr::col(("r", "run_id")).equals(("a", "run_id")))
        .and_where(Expr::col(("r", "id")).equals(("a", "resource_id")))
        .and_where(Expr::col(("r", "version_id")).equals(("a", "row_id")))
        .and_where(Expr::col(("r", "audience")).equals(("a", "qualifier")))
        .and_where(Expr::col(("r", "removed_at")).is_null())
        .take();
    let quiz = Query::select()
        .expr(Expr::val(None::<String>))
        .expr(Expr::val(false))
        .expr(Expr::val(false))
        .expr(Expr::val(true))
        .from_as(("private", "course_quizzes"), "q")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_quiz_versions"),
            "v",
            Expr::col(("v", "run_id"))
                .equals(("q", "run_id"))
                .and(Expr::col(("v", "version")).equals(("q", "version")))
                .and(Expr::col(("v", "published")).eq(true)),
        )
        .and_where(Expr::col(("a", "kind")).eq("course_quiz_published"))
        .and_where(Expr::col(("q", "run_id")).equals(("a", "run_id")))
        .and_where(Expr::col(("a", "resource_id")).equals(("q", "run_id")))
        .and_where(Expr::col(("v", "version")).equals(("a", "revision")))
        .take();
    let attendance = Query::select()
        .expr(Expr::col(("m", "user_id")))
        .expr(Expr::val(false))
        .expr(Expr::val(false))
        .expr(Expr::val(false))
        .from_as(("public", "course_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_attendance"),
            "m",
            Expr::col(("m", "session_id"))
                .equals(("s", "id"))
                .and(Expr::col(("m", "user_id")).equals(("a", "person"))),
        )
        .and_where(Expr::col(("a", "kind")).eq("course_attendance_updated"))
        .and_where(Expr::col(("s", "course_run_id")).equals(("a", "run_id")))
        .and_where(Expr::col(("s", "id")).equals(("a", "resource_id")))
        .and_where(Expr::col(("s", "id")).equals(("a", "row_id")))
        .take();
    let completion = Query::select()
        .expr(Expr::col(("r", "user_id")))
        .expr(Expr::val(false))
        .expr(Expr::val(false))
        .expr(Expr::val(false))
        .from_as(("private", "course_completion_records"), "r")
        .and_where(Expr::col(("r", "run_id")).equals(("a", "run_id")))
        .and_where(Expr::col(("r", "id")).equals(("a", "resource_id")))
        .and_where(
            Expr::col(("a", "kind"))
                .eq("course_completion_issued")
                .and(Expr::col(("r", "revoked_at")).is_null())
                .and(Expr::col(("r", "user_id")).equals(("a", "actor")))
                .or(Expr::col(("a", "kind"))
                    .eq("course_completion_revoked")
                    .and(Expr::col(("r", "revoked_at")).is_not_null())
                    .and(Expr::col(("r", "id")).equals(("a", "row_id")))
                    .and(Expr::col(("r", "revoked_by")).equals(("a", "actor")))),
        )
        .take();
    let lateral = prep
        .union(UnionType::All, question)
        .union(UnionType::All, resource)
        .union(UnionType::All, quiz)
        .union(UnionType::All, attendance)
        .union(UnionType::All, completion)
        .take();
    Query::select()
        .column(("a", sea_query::Asterisk))
        .columns([
            ("x", "only_user"),
            ("x", "staff"),
            ("x", "clients"),
            ("x", "learners"),
        ])
        .from_as(("private", "learning_notice_scope"), "a")
        .join_lateral(JoinType::InnerJoin, lateral, "x", Expr::val(true))
        .and_where(Expr::col(("a", "workspace_enabled")).eq(true))
        .take()
}
