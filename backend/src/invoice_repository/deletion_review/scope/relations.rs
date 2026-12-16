use super::Key;
use Link::{Direct, Session};

#[derive(Clone, Copy)]
pub(super) enum Link {
    Direct(Key),
    Session,
}

pub(super) const OWNED: &[(&str, Link)] = &[
    ("private.course_creator_drafts", Direct(Key::CourseRun)),
    ("private.academy_course_draft_requests", Direct(Key::Run)),
    ("private.course_class_assignments", Direct(Key::Course)),
    ("private.course_workspace_settings", Direct(Key::Run)),
    ("private.course_preparation_items", Direct(Key::Run)),
    ("private.academy_preparation_requests", Direct(Key::Course)),
    ("private.course_readiness_settings", Direct(Key::CourseRun)),
    ("private.course_readiness_tasks", Direct(Key::CourseRun)),
    (
        "private.course_instruction_receipts",
        Direct(Key::CourseRun),
    ),
    ("private.course_readiness_events", Direct(Key::CourseRun)),
    ("private.course_content_drafts", Direct(Key::CourseRun)),
    ("private.course_content_revisions", Direct(Key::CourseRun)),
    ("private.course_welcome_revisions", Direct(Key::CourseRun)),
    ("private.course_meeting_links", Direct(Key::CourseRun)),
    ("private.course_start_policies", Direct(Key::CourseRun)),
    ("private.course_start_alerts", Direct(Key::CourseRun)),
    ("private.course_closeout_reviews", Direct(Key::CourseRun)),
    ("private.course_prepared_days", Direct(Key::CourseRun)),
    ("private.course_exam_settings", Direct(Key::Run)),
    ("private.course_exam_preparation", Direct(Key::Run)),
    ("private.course_exam_documents", Direct(Key::Run)),
    ("private.course_teaching_outlines", Direct(Key::CourseRun)),
    ("private.course_access_preparation", Direct(Key::CourseRun)),
    (
        "private.training_control_acknowledgements",
        Direct(Key::Run),
    ),
    ("private.training_course_delivery", Direct(Key::CourseRun)),
    ("private.training_session_delivery", Session),
];
