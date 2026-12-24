//! Notifications for committed LMS writes. Recipient facts and the write view
//! are pinned to the same course, operation and mutation within the transaction.
mod dao;
use super::ReadError;
use sqlx::PgConnection;
type Result<T> = std::result::Result<T, ReadError>;

#[derive(Clone, Copy)]
pub(super) enum Notice<'a> {
    Preparation(&'a str),
    Question,
    Answer(&'a str),
    Resource {
        version: &'a str,
        audience: &'a str,
    },
    Quiz(i32),
    BankQuiz(i32),
    Attendance {
        session: &'a str,
        learner: &'a str,
    },
    SessionAttendance {
        session: &'a str,
        learner: &'a str,
    },
    CompletionIssued,
    CompletionRevoked(&'a str),
    Weighted {
        learner: &'a str,
        revision: i32,
    },
    TextExam {
        learner: &'a str,
        exam_revision: i32,
        revision: i32,
    },
    Enrolment(&'a str),
    ParticipantEnrolment(&'a str),
    Assignment(&'a str),
}

impl Notice<'_> {
    fn kind(self) -> &'static str {
        match self {
            Self::Preparation(..) => "course_preparation_updated",
            Self::Question => "course_question",
            Self::Answer(..) => "course_answer",
            Self::Resource { .. } => "course_resource_shared",
            Self::Quiz(..) | Self::BankQuiz(..) => "course_quiz_published",
            Self::Attendance { .. } | Self::SessionAttendance { .. } => "course_attendance_updated",
            Self::CompletionIssued => "course_completion_issued",
            Self::CompletionRevoked(..) => "course_completion_revoked",
            Self::Weighted { .. } => "course_weighted_grade_released",
            Self::TextExam { .. } => "course_text_exam_graded",
            Self::Enrolment(..) | Self::ParticipantEnrolment(..) => "academy_course_enrolled",
            Self::Assignment(..) => "course_assignment_published",
        }
    }

    fn recipients_view(self) -> &'static str {
        match self {
            Self::Preparation(..)
            | Self::Question
            | Self::Answer(..)
            | Self::Resource { .. }
            | Self::Quiz(..)
            | Self::Attendance { .. }
            | Self::CompletionIssued
            | Self::CompletionRevoked(..) => "learning_notice_recipients_workspace",
            Self::SessionAttendance { .. } => "learning_notice_recipients_session_attendance",
            Self::BankQuiz(..) => "learning_notice_recipients_bank_quiz",
            Self::Weighted { .. } => "learning_notice_recipients_weighted",
            Self::TextExam { .. } => "learning_notice_recipients_exam",
            Self::Enrolment(..) => "learning_notice_recipients_enrolled",
            Self::ParticipantEnrolment(..) => "learning_notice_recipients_participant_enrolled",
            Self::Assignment(..) => "learning_notice_recipients_assigned",
        }
    }

    fn write_view(self) -> &'static str {
        match self {
            Self::Preparation(..)
            | Self::Question
            | Self::Answer(..)
            | Self::Resource { .. }
            | Self::Quiz(..)
            | Self::Attendance { .. }
            | Self::CompletionIssued
            | Self::CompletionRevoked(..) => "learning_notice_write_workspace",
            Self::SessionAttendance { .. } => "learning_notice_write_session_attendance",
            Self::BankQuiz(..) => "learning_notice_write_bank_quiz",
            Self::Weighted { .. } => "learning_notice_write_weighted",
            Self::TextExam { .. } => "learning_notice_write_exam",
            Self::Enrolment(..) => "learning_notice_write_enrolled",
            Self::ParticipantEnrolment(..) => "learning_notice_write_participant_enrolled",
            Self::Assignment(..) => "learning_notice_write_assigned",
        }
    }

    pub(super) async fn arm(self, db: &mut PgConnection, run: &str) -> Result<()> {
        let (row, person, revision, qualifier) = match self {
            Self::Preparation(id)
            | Self::Answer(id)
            | Self::CompletionRevoked(id)
            | Self::Assignment(id) => (id, "", None, String::new()),
            Self::Quiz(version) | Self::BankQuiz(version) => ("", "", Some(version), String::new()),
            Self::Attendance { session, learner }
            | Self::SessionAttendance { session, learner } => {
                (session, learner, None, String::new())
            }
            Self::Enrolment(person) | Self::ParticipantEnrolment(person) => {
                ("", person, None, String::new())
            }
            Self::Weighted { learner, revision } => ("", learner, Some(revision), String::new()),
            Self::TextExam {
                learner,
                exam_revision,
                revision,
            } => ("", learner, Some(revision), exam_revision.to_string()),
            Self::Resource { version, audience } => (version, "", None, audience.to_owned()),
            Self::CompletionIssued | Self::Question => ("", "", None, String::new()),
        };
        local_context!(db,
            "learning_notice_kind" => self.kind(),
            "learning_notice_run" => run,
            "learning_notice_row" => row,
            "learning_notice_person" => person,
            "learning_notice_revision" => revision.map(|v|v.to_string()).unwrap_or_default(),
            "learning_notice_qualifier" => qualifier,
            "learning_notice_resource" => "",
        )
        .await?;
        Ok(())
    }

    pub(super) async fn emit(self, db: &mut PgConnection, resource: &str) -> Result<()> {
        local_context!(&mut *db, "learning_notice_resource" => resource).await?;
        if super::notice_policy::optional(self.kind()) {
            let selected =
                super::notice_policy::recipients(db, "learning", self.kind(), resource, &[])
                    .await?;
            if !selected.is_empty() {
                dao::emit(
                    db,
                    self.recipients_view(),
                    self.write_view(),
                    Some(&selected),
                    true,
                )
                .await?;
            }
            return super::notice_policy::finish(db).await;
        }
        dao::emit(
            db,
            self.recipients_view(),
            self.write_view(),
            None,
            !matches!(self, Self::Assignment(..)),
        )
        .await?;
        Ok(())
    }
}
