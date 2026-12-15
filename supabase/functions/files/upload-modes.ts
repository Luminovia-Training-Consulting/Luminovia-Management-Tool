/** Parse the narrow course-material multipart transport before file-side effects. */
import type { FileRequest } from "./file-request.ts";

export const assignmentSubmissionQuery = "?mode=assignment-submission";
export const courseSubmissionQuery = "?mode=course-submission";
export const courseScormQuery = "?mode=scorm-package";
export const courseH5pQuery = "?mode=h5p-package";
export const academyMaterialQuery = "?mode=academy-material";
export const academyStudentExamQuery = "?mode=academy-student-exam";
export const academyCourseChatQuery = "?mode=academy-course-chat";
export const academyAttendanceQuery = "?mode=academy-attendance";
export const academyAnswerKeyQuery = "?mode=academy-answer-key";
export const academyMaterialMaxBytes = 10 * 1024 * 1024;

const MAX_FILE_SIZE = 100 * 1024 * 1024;

export function legacyFileRequest(
  url: URL,
  multipart: boolean,
): FileRequest | null {
  const query = url.search;
  const mode = url.searchParams.get("mode");
  const learningReadAction = mode === "scorm-download"
    ? "course_scorm_download"
    : mode === "h5p-download"
    ? "course_h5p_download"
    : mode === "peer-feedback-download"
    ? "course_peer_feedback_download"
    : null;
  if (learningReadAction && query !== `?mode=${mode}`) return null;

  const examReservation = query === academyStudentExamQuery ||
    query === academyAnswerKeyQuery;
  const academyIntake = query === academyCourseChatQuery ||
    query === academyAttendanceQuery || examReservation ||
    query === academyMaterialQuery;
  const examSubmission = query === "?mode=exam-submission";
  const assignmentSubmission = query === assignmentSubmissionQuery;
  const portfolioUpload = query === "?mode=portfolio-evidence";
  const expenseUpload = query === "?mode=expense-receipt";
  const archiveFormat = query === courseScormQuery
    ? "scorm"
    : query === courseH5pQuery
    ? "h5p"
    : null;
  const submissionIntake = query === courseSubmissionQuery || examSubmission ||
    assignmentSubmission;
  const scopedIntake = academyIntake || submissionIntake || portfolioUpload ||
    expenseUpload || archiveFormat !== null;
  if ((scopedIntake && !multipart) || (learningReadAction && multipart)) {
    return null;
  }
  return {
    scopedIntake,
    learningReadAction,
    archiveFormat,
    maxBytes: scopedIntake ? academyMaterialMaxBytes : MAX_FILE_SIZE,
  };
}
