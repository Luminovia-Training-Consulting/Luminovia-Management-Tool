//! Course milestones belong to the same transaction as the command. No URL,
//! signing key or message content crosses this boundary.
mod dao;
use super::ReadError;
use sqlx::{PgConnection, Row};

#[derive(Clone, Copy)]
pub(super) enum Milestone {
    Assigned,
    Released,
    Enrolment,
    ParticipantEnrolment,
    PathwayEnrolment,
    ExamDocument,
    ExamScheduleSetting,
    ExamLockSetting,
    TextExam,
    Attendance,
    Completion,
    WorkspaceMaterial,
    PublishMaterial,
}
#[must_use]
pub(super) struct Pending(Option<Milestone>);
impl Milestone {
    fn source(self) -> &'static str {
        match self {
            Self::Assigned => "assigned",
            Self::Released => "released",
            Self::Enrolment | Self::ParticipantEnrolment | Self::PathwayEnrolment => "enrolment",
            Self::ExamDocument => "exam_document",
            Self::ExamScheduleSetting | Self::ExamLockSetting => "exam_setting",
            Self::TextExam => "text_exam",
            Self::Attendance => "attendance",
            Self::Completion => "completion",
            Self::WorkspaceMaterial | Self::PublishMaterial => "material",
        }
    }

    fn source_view(self) -> &'static str {
        match self {
            Self::Assigned => "course_hook_source_assigned",
            Self::Released => "course_hook_source_released",
            Self::Enrolment => "course_hook_source_enrolment",
            Self::ParticipantEnrolment => "course_hook_source_participant_enrolment",
            Self::PathwayEnrolment => "course_hook_source_pathway_enrolment",
            Self::ExamDocument => "course_hook_source_exam_document",
            Self::ExamScheduleSetting => "course_hook_source_exam_schedule_setting",
            Self::ExamLockSetting => "course_hook_source_exam_lock_setting",
            Self::TextExam => "course_hook_source_text_exam",
            Self::Attendance => "course_hook_source_attendance",
            Self::Completion => "course_hook_source_completion",
            Self::WorkspaceMaterial => "course_hook_source_workspace_material",
            Self::PublishMaterial => "course_hook_source_publish_material",
        }
    }

    fn recipients_view(self) -> &'static str {
        match self {
            Self::Assigned => "course_hook_recipients_assigned",
            Self::Released => "course_hook_recipients_released",
            Self::Enrolment => "course_hook_recipients_enrolment",
            Self::ParticipantEnrolment => "course_hook_recipients_participant_enrolment",
            Self::PathwayEnrolment => "course_hook_recipients_pathway_enrolment",
            Self::ExamDocument => "course_hook_recipients_exam_document",
            Self::ExamScheduleSetting => "course_hook_recipients_exam_schedule_setting",
            Self::ExamLockSetting => "course_hook_recipients_exam_lock_setting",
            Self::TextExam => "course_hook_recipients_text_exam",
            Self::Attendance => "course_hook_recipients_attendance",
            Self::Completion => "course_hook_recipients_completion",
            Self::WorkspaceMaterial => "course_hook_recipients_workspace_material",
            Self::PublishMaterial => "course_hook_recipients_publish_material",
        }
    }

    fn queue_view(self) -> &'static str {
        match self {
            Self::Assigned => "course_hook_queue_assigned",
            Self::Released => "course_hook_queue_released",
            Self::Enrolment => "course_hook_queue_enrolment",
            Self::ParticipantEnrolment => "course_hook_queue_participant_enrolment",
            Self::PathwayEnrolment => "course_hook_queue_pathway_enrolment",
            Self::ExamDocument => "course_hook_queue_exam_document",
            Self::ExamScheduleSetting => "course_hook_queue_exam_schedule_setting",
            Self::ExamLockSetting => "course_hook_queue_exam_lock_setting",
            Self::TextExam => "course_hook_queue_text_exam",
            Self::Attendance => "course_hook_queue_attendance",
            Self::Completion => "course_hook_queue_completion",
            Self::WorkspaceMaterial => "course_hook_queue_workspace_material",
            Self::PublishMaterial => "course_hook_queue_publish_material",
        }
    }

    fn event(self) -> &'static str {
        match self {
            Self::Assigned | Self::Released => "course.assignment_changed",
            Self::Enrolment | Self::ParticipantEnrolment | Self::PathwayEnrolment => {
                "course.enrolment_changed"
            }
            Self::ExamDocument
            | Self::ExamScheduleSetting
            | Self::ExamLockSetting
            | Self::TextExam => "course.exam_published",
            Self::Attendance => "course.attendance_changed",
            Self::Completion => "course.completion_changed",
            Self::WorkspaceMaterial | Self::PublishMaterial => "course.material_published",
        }
    }

    // Call only after locking and comparing the previous row. An unmarked
    // operation continues through the installed trigger, including no-ops.
    pub(super) async fn arm(
        self,
        db: &mut PgConnection,
        changed: bool,
    ) -> Result<Pending, ReadError> {
        if changed {
            local_context!(db, "milestone_write" => self.source()).await?;
        }
        Ok(Pending(changed.then_some(self)))
    }
}

impl Pending {
    pub(super) async fn finish(self, db: &mut PgConnection, key: &str) -> Result<(), ReadError> {
        let Some(kind) = self.0 else { return Ok(()) };
        // Clear the write marker before any other commands. The source view
        // independently verifies the row, the source command and the transaction.
        local_context!(&mut *db,
            "milestone_write" => "",
            "milestone_kind" => kind.source(),
            "milestone_key" => key,
            "milestone_event" => super::request_keys::fresh()?,
        )
        .await?;
        enqueue(db, kind).await?;
        local_context!(db,
            "milestone_kind" => "",
            "milestone_key" => "",
            "milestone_event" => "",
        )
        .await?;
        Ok(())
    }
}

async fn enqueue(db: &mut PgConnection, kind: Milestone) -> Result<(), ReadError> {
    let Some(row) = dao::source(&mut *db, kind).await? else {
        return Ok(());
    };
    let internal: bool = row.try_get("internal")?;
    let allowed = match kind {
        Milestone::ExamDocument | Milestone::ExamScheduleSetting | Milestone::ExamLockSetting => {
            row.try_get::<bool, _>("required")? && row.try_get::<bool, _>("clean")?
        }
        Milestone::WorkspaceMaterial | Milestone::PublishMaterial => {
            row.try_get::<bool, _>("clean")?
                && match row.try_get::<&str, _>("audience")? {
                    "all" | "client" => true,
                    "participants" => !internal,
                    _ => false,
                }
        }
        _ => true,
    };
    if !allowed {
        return Ok(());
    }
    let premium = !matches!(kind, Milestone::Assigned | Milestone::Released);
    let mut epoch = None;
    let mut release = None;
    if internal {
        if premium {
            if row.try_get::<Option<bool>, _>("enabled")? != Some(true)
                || row.try_get::<Option<bool>, _>("activation")? != Some(true)
            {
                return Ok(());
            }
            epoch = Some(
                row.try_get::<Option<i32>, _>("webhook_access_epoch")?
                    .unwrap_or(row.try_get::<i32, _>("version")?),
            );
        }
    } else {
        if row.try_get::<bool, _>("standard_only")?
            && matches!(
                kind,
                Milestone::ExamDocument
                    | Milestone::ExamScheduleSetting
                    | Milestone::ExamLockSetting
                    | Milestone::TextExam
                    | Milestone::Completion
            )
        {
            return Ok(());
        }
        release = Some(row.try_get::<&str, _>("installed_release")?);
    }
    // One UUID per event, shared across subscriptions. The table's unique
    // source_transaction key collapses repeated changes and legacy side effects.
    dao::enqueue(db, kind, row.try_get("course_id")?, epoch, release, premium).await?;
    Ok(())
}
