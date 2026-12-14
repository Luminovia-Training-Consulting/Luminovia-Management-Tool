//! Classify the immutable upload and its actor before acquiring or writing a
//! lease. Every write still rechecks the current database authorization, file
//! links, scanner digest, exam window and deletion fences.
use super::{DENIED, Result, Row};
use sqlx::postgres::PgRow;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Scope {
    Academy,
    Submission,
    Learning,
}
impl Scope {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Academy => "academy",
            Self::Submission => "submission",
            Self::Learning => "learning",
        }
    }

    pub(super) fn admit(self, row: &PgRow) -> Result<()> {
        let staff = row.try_get::<bool, _>("manager")? || row.try_get::<bool, _>("teacher")?;
        let client = row.try_get::<bool, _>("client")?;
        let verified = row.try_get::<bool, _>("verified")?;
        let learner = verified && row.try_get::<bool, _>("learner")?;
        let premium = row.try_get::<bool, _>("premium")?;
        let kind = row.try_get::<&str, _>("kind")?;
        let purpose = row.try_get::<Option<&str>, _>("purpose")?;
        let allowed = match (self, kind, purpose) {
            (Self::Learning, "portfolio_evidence", None) => verified,
            (Self::Learning, "scorm_package" | "h5p_package", None) => staff,
            (Self::Academy, "chat", Some("course_chat")) => premium && (staff || learner),
            (Self::Academy, "material", Some("material")) => staff || client,
            (Self::Academy, "material", Some("attendance_evidence" | "student_exam")) => {
                premium && (staff || client && !row.try_get::<bool, _>("mixed")?)
            }
            (Self::Academy, "material", Some("exam_staff")) => premium && staff,
            (Self::Submission, "participant_submission", None) => premium && learner,
            _ => false,
        };
        if !allowed {
            return Err(DENIED);
        }
        Ok(())
    }
}
