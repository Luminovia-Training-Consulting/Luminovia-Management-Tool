use super::quiz_version;
use crate::commands::{Commands, path, setting, setting_uuid, uid};
use sea_query::JoinType::InnerJoin;
use sea_query::{Expr, ExprTrait, Query};

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let run = setting_uuid("luminovia.quiz_effect_run");
    let version = quiz_version();
    let attempt = Query::select()
        .expr(1)
        .from_as(("private", "ws_writer"), "w")
        .join_as(
            InnerJoin,
            ("private", "course_quiz_attempts"),
            "a",
            Expr::col(("a", "run_id"))
                .equals(("w", "id"))
                .and(Expr::col(("a", "user_id")).eq(uid())),
        )
        .and_where(Expr::col(("w", "learner")))
        .and_where(Expr::col(("w", "premium")))
        .and_where(Expr::col(("w", "operation")).eq("quiz_attempt"))
        .and_where(Expr::col(("w", "id")).eq(run.clone()))
        .and_where(Expr::col(("a", "quiz_version")).eq(version.clone()))
        .and_where(Expr::col(("a", "request_id")).eq(setting_uuid("luminovia.quiz_effect_request")))
        .take();
    let scope = path()
        .is_in([
            "/rpc/course_workspace_action",
            "/rpc/academy_learning_action",
        ])
        .and(setting("luminovia.quiz_draft_effect").eq("accepted-v1"))
        .and(Expr::exists(attempt));
    let owned = Expr::col("run_id")
        .eq(run)
        .and(Expr::col("quiz_version").eq(version))
        .and(Expr::col("user_id").eq(uid()));
    c.install_built(
        "learning_effect_",
        scope,
        &[(
            "accepted_quiz_draft",
            "run_id,quiz_version,user_id",
            "private.course_quiz_answer_drafts",
            owned,
            "select,delete",
        )],
    )
}
