//! Course, role and learner constraints are applied before any row is returned.
//! Policy changes and closeout use disjoint write capabilities.
use super::Projection;
#[path = "progress/closeout.rs"]
mod closeout;
#[path = "progress/details.rs"]
mod details;
#[path = "progress/facts.rs"]
mod facts;
#[path = "progress/scope.rs"]
mod scope;
#[path = "progress/tasks.rs"]
mod tasks;
#[path = "progress/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("progress_scope", scope::progress_scope()),
    built_view!("progress_context", scope::progress_context()),
    built_view!("progress_members", scope::progress_members()),
    built_view!("progress_subject", scope::progress_subject()),
    built_view!("progress_sessions", details::progress_sessions()),
    built_view!("progress_marks", details::progress_marks()),
    built_view!("progress_scores", details::progress_scores()),
    built_view!("progress_policies", details::progress_policies()),
    built_view!("progress_assignments", details::progress_assignments()),
    built_view!("progress_framework", details::progress_framework()),
    built_view!("progress_certificates", details::progress_certificates()),
    built_view!("progress_decisions", details::progress_decisions()),
    built_view!("progress_levels", facts::progress_levels()),
    built_view!("progress_review_facts", facts::progress_review_facts()),
    built_view!("progress_quiz_attempts", facts::progress_quiz_attempts()),
    built_view!("progress_followups", facts::progress_followups()),
    built_view!(
        "progress_closeout_facts",
        closeout::progress_closeout_facts()
    ),
    built_view!("progress_staff", tasks::progress_staff()),
    built_view!("progress_saved", tasks::progress_saved()),
    built_view!("progress_visible_tasks", tasks::progress_visible_tasks()),
    built_view!("progress_original_tasks", tasks::progress_original_tasks()),
    built_view!("progress_own_tasks", tasks::progress_own_tasks()),
];

pub(super) fn commands(
    c: &mut crate::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    write::commands(c)
}
