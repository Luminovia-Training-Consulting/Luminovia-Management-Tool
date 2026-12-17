//! An answer key is never part of a learner projection. The quiz draft
//! validator needs only option counts and the actor's current draw.
use super::Projection;
#[path = "assessments/reads.rs"]
mod reads;
#[path = "assessments/write.rs"]
mod write;

pub(super) use write::commands;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("assessment_course", reads::assessment_course()),
    built_view!("assessment_questions", reads::assessment_questions()),
    built_view!("assessment_bank", reads::assessment_bank()),
    built_view!("assessment_sources", reads::assessment_sources()),
    built_view!("assessment_quiz_slots", reads::assessment_quiz_slots()),
    built_view!(
        "assessment_quiz_shape_v2",
        reads::assessment_quiz_shape_v2()
    ),
    built_view!("assessment_accepted", reads::assessment_accepted()),
    built_view!("assessment_clock", reads::assessment_clock()),
    built_view!(
        "assessment_own_allowances",
        reads::assessment_own_allowances()
    ),
    built_view!(
        "assessment_paper_versions",
        crate::exam_papers::versions(crate::exam_papers::Scope::Assessment)
    ),
    // Only the learner's own current submission may be locked. Paper
    // versions are separate and never authorize a submission file.
    built_view!("assessment_upload", reads::assessment_upload()),
    built_view!("assessment_text_roster", reads::assessment_text_roster()),
    built_view!("assessment_time_history", reads::assessment_time_history()),
    built_view!("assessment_text_exams", reads::assessment_text_exams()),
    built_view!(
        "assessment_text_attempts",
        reads::assessment_text_attempts()
    ),
    built_view!(
        "assessment_review_versions",
        reads::assessment_review_versions()
    ),
    built_view!(
        "assessment_review_current",
        reads::assessment_review_current()
    ),
];
