use super::quiz_version;
use crate::commands::{Commands, path, setting, setting_uuid};
use sea_query::JoinType::InnerJoin;
use sea_query::{Expr, ExprTrait, Query};

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let run = setting_uuid("luminovia.quiz_effect_run");
    let version = quiz_version();
    let workspace = Query::select()
        .expr(1)
        .from_as(("private", "ws_writer"), "w")
        .and_where(Expr::col(("w", "id")).equals(("q", "run_id")))
        .and_where(Expr::col(("w", "staff")))
        .and_where(Expr::col(("w", "premium")))
        .and_where(Expr::col(("w", "operation")).eq("quiz_config"))
        .take();
    let assessment = Query::select()
        .expr(1)
        .from_as(("private", "assessment_course"), "c")
        .and_where(Expr::col(("c", "id")).equals(("q", "run_id")))
        .and_where(Expr::col(("c", "staff")))
        .and_where(Expr::col(("c", "writable")))
        .take();
    let saved = Query::select()
        .expr(1)
        .from_as(("private", "course_quizzes"), "q")
        .join_as(
            InnerJoin,
            ("private", "course_quiz_versions"),
            "v",
            Expr::col(("v", "run_id"))
                .equals(("q", "run_id"))
                .and(Expr::col(("v", "version")).equals(("q", "version"))),
        )
        .and_where(Expr::col(("q", "run_id")).eq(run.clone()))
        .and_where(Expr::col(("q", "version")).eq(version.clone()))
        .and_where(
            path()
                .is_in([
                    "/rpc/course_workspace_action",
                    "/rpc/academy_learning_action",
                ])
                .and(Expr::exists(workspace))
                .or(path()
                    .eq("/rpc/course_question_bank_action")
                    .and(Expr::exists(assessment))),
        )
        .take();
    let scope = setting("luminovia.quiz_draft_effect")
        .eq("superseded-v1")
        .and(Expr::exists(saved));
    c.install_built(
        "learning_effect_",
        scope,
        &[(
            "superseded_quiz_drafts",
            "run_id,quiz_version",
            "private.course_quiz_answer_drafts",
            Expr::col("run_id")
                .eq(run)
                .and(Expr::col("quiz_version").lt(version)),
            "select,delete",
        )],
    )
}
