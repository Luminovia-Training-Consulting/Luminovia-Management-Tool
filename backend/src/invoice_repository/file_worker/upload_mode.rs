use crate::upload_policy::ArchiveFormat;

/// Shared by request admission and reservation. Only a bare URL permits
/// general documents, even when the reservation worker is called directly.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum UploadMode {
    General,
    AcademyMaterial,
    AcademyStudentExam,
    AcademyAnswerKey,
    AcademyCourseChat,
    AcademyAttendance,
    CourseSubmission,
    ExamSubmission,
    AssignmentSubmission,
    ScormPackage,
    H5PPackage,
    PortfolioEvidence,
    ExpenseReceipt,
}
impl UploadMode {
    pub(super) fn parse(query: &str) -> Option<Self> {
        Some(match query {
            "" => Self::General,
            "?mode=academy-material" => Self::AcademyMaterial,
            "?mode=academy-student-exam" => Self::AcademyStudentExam,
            "?mode=academy-answer-key" => Self::AcademyAnswerKey,
            "?mode=academy-course-chat" => Self::AcademyCourseChat,
            "?mode=academy-attendance" => Self::AcademyAttendance,
            "?mode=course-submission" => Self::CourseSubmission,
            "?mode=exam-submission" => Self::ExamSubmission,
            "?mode=assignment-submission" => Self::AssignmentSubmission,
            "?mode=scorm-package" => Self::ScormPackage,
            "?mode=h5p-package" => Self::H5PPackage,
            "?mode=portfolio-evidence" => Self::PortfolioEvidence,
            "?mode=expense-receipt" => Self::ExpenseReceipt,
            _ => return None,
        })
    }
    pub(super) fn target(self) -> Option<&'static str> {
        match self {
            UploadMode::AcademyMaterial
            | UploadMode::AcademyStudentExam
            | UploadMode::AcademyAnswerKey => Some("academy_course_id"),
            UploadMode::AcademyCourseChat => Some("academy_room_id"),
            UploadMode::AcademyAttendance => Some("academy_session_id"),
            UploadMode::CourseSubmission
            | UploadMode::ExamSubmission
            | UploadMode::AssignmentSubmission => Some("course_run_id"),
            UploadMode::ScormPackage => Some("scorm_course_id"),
            UploadMode::H5PPackage => Some("h5p_course_id"),
            UploadMode::General | UploadMode::PortfolioEvidence | UploadMode::ExpenseReceipt => {
                None
            }
        }
    }
    pub(super) fn archive(self) -> Option<ArchiveFormat> {
        match self {
            UploadMode::ScormPackage => Some(ArchiveFormat::Scorm),
            UploadMode::H5PPackage => Some(ArchiveFormat::H5p),
            _ => None,
        }
    }
}
