/** Parse the narrow course-material multipart transport before file-side effects. */
import type { FileRequest } from "./file-request.ts";

const academyMaterialMaxBytes = 10 * 1024 * 1024;
const MAX_FILE_SIZE = 100 * 1024 * 1024;

// Used only by the mixed gateway. The native worker owns both projections
// when storage-only mode is active.
export function uploadMode(query: string) {
  const examReservation = query === "?mode=academy-student-exam"
    ? "reserve_academy_student_exam_pdf"
    : query === "?mode=academy-answer-key"
    ? "reserve_academy_answer_key_pdf"
    : null;
  const academyChat = query === "?mode=academy-course-chat";
  const academyAttendance = query === "?mode=academy-attendance";
  const academyIntake = academyChat || academyAttendance ||
    examReservation !== null || query === "?mode=academy-material";
  const examSubmission = query === "?mode=exam-submission";
  const assignmentSubmission = query === "?mode=assignment-submission";
  const portfolioUpload = query === "?mode=portfolio-evidence";
  const expenseUpload = query === "?mode=expense-receipt";
  const archiveFormat: FileRequest["archiveFormat"] =
    query === "?mode=scorm-package"
      ? "scorm"
      : query === "?mode=h5p-package"
      ? "h5p"
      : null;
  const submissionIntake = query === "?mode=course-submission" ||
    examSubmission || assignmentSubmission;
  return {
    academyChat,
    academyAttendance,
    academyIntake,
    examReservation,
    examSubmission,
    assignmentSubmission,
    portfolioUpload,
    expenseUpload,
    archiveFormat,
    submissionIntake,
  };
}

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

  const {
    academyIntake,
    submissionIntake,
    portfolioUpload,
    expenseUpload,
    archiveFormat,
  } = uploadMode(query);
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

export function academyMaterialCourse(
  form: FormData,
  intake: boolean,
): string | null {
  return scopedTarget(form, intake, "academy_course_id");
}

export function academyChatRoom(
  form: FormData,
  intake: boolean,
): string | null {
  return scopedTarget(form, intake, "academy_room_id");
}

/** Parse the run and, for assignment intake, admit exactly one assignment ID field. */
export function courseSubmissionRun(
  form: FormData,
  intake: boolean,
  assignment = false,
): string | null {
  return scopedTarget(
    form,
    intake,
    "course_run_id",
    assignment ? ["assignment_id"] : [],
  );
}

/** Use a separate multipart field so a ZIP cannot enter generic course submissions. */
export function courseArchiveRun(
  form: FormData,
  format: "scorm" | "h5p" | null,
): string | null {
  const scorm = scopedTarget(form, format === "scorm", "scorm_course_id");
  const h5p = scopedTarget(form, format === "h5p", "h5p_course_id");
  return scorm ?? h5p;
}

export function academyAttendanceSession(
  form: FormData,
  intake: boolean,
): string | null {
  return scopedTarget(form, intake, "academy_session_id");
}

function scopedTarget(
  form: FormData,
  intake: boolean,
  field:
    | "academy_course_id"
    | "academy_room_id"
    | "academy_session_id"
    | "course_run_id"
    | "scorm_course_id"
    | "h5p_course_id",
  extra: string[] = [],
) {
  const course = form.get(field);
  if (!intake && course === null) return null;
  if (
    !intake || typeof course !== "string" ||
    !/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(
      course,
    ) ||
    !exactFields(form, [field, "client_id", "file", ...extra])
  ) throw new Error("invalid_request");
  return course;
}

// Comparing comma-joined field names aliases a single key containing commas
// with multiple fields. Consume each allowed key only once.
function exactFields(form: FormData, names: string[]) {
  const expected = new Set(names);
  for (const key of form.keys()) {
    if (!expected.delete(key)) return false;
  }
  return expected.size === 0;
}
