import {
  academyAnswerKeyQuery,
  academyAttendanceQuery,
  academyAttendanceSession,
  academyChatRoom,
  academyCourseChatQuery,
  academyMaterialCourse,
  academyMaterialQuery,
  academyStudentExamQuery,
  assignmentSubmissionQuery,
  courseArchiveRun,
  courseH5pQuery,
  courseScormQuery,
  courseSubmissionQuery,
  courseSubmissionRun,
} from "./academy-material.ts";

const uuid = (value: unknown): value is string =>
  typeof value === "string" &&
  /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(value);

import type { UploadInput } from "./upload-input.ts";

function invalid(): never {
  throw new Error("invalid_request");
}

function optionalString(value: FormDataEntryValue | null): string | null {
  if (value === null || value === "") return null;
  return typeof value === "string" ? value : invalid();
}

/** Parse upload target metadata while leaving file byte validation to the gateway. */
export function legacyUpload(form: FormData, query: string): UploadInput {
  const examReservation = query === academyStudentExamQuery
    ? "reserve_academy_student_exam_pdf"
    : query === academyAnswerKeyQuery
    ? "reserve_academy_answer_key_pdf"
    : null;
  const academyChat = query === academyCourseChatQuery;
  const academyAttendance = query === academyAttendanceQuery;
  const academyIntake = academyChat || academyAttendance ||
    examReservation !== null || query === academyMaterialQuery;
  const examSubmission = query === "?mode=exam-submission";
  const assignmentSubmission = query === assignmentSubmissionQuery;
  const portfolioUpload = query === "?mode=portfolio-evidence";
  const expenseUpload = query === "?mode=expense-receipt";
  const archiveFormat = query === courseScormQuery
    ? "scorm"
    : query === courseH5pQuery
    ? "h5p"
    : null;
  const submissionIntake = query === courseSubmissionQuery ||
    examSubmission || assignmentSubmission;
  if (
    (portfolioUpload || expenseUpload) && (
      [...form.keys()].some((field) =>
        field !== "file" && field !== "client_id"
      ) ||
      form.getAll("file").length !== 1 ||
      form.getAll("client_id").length !== 1
    )
  ) invalid();

  const rawCompany = form.get("contract_organisation_id");
  const companyUpload = form.get("kind") === "organisation_contract";
  if (companyUpload || rawCompany !== null) {
    const allowedFields = [
      "file",
      "kind",
      "client_id",
      "contract_organisation_id",
    ];
    if (
      !companyUpload || !uuid(rawCompany) || query !== "" ||
      [...form.keys()].some((field) => !allowedFields.includes(field)) ||
      allowedFields.some((field) => form.getAll(field).length !== 1)
    ) invalid();
  }

  const materialRun = academyMaterialCourse(
    form,
    academyIntake && !academyChat && !academyAttendance,
  );
  const chatRoom = academyChatRoom(form, academyChat);
  const attendanceSession = academyAttendanceSession(form, academyAttendance);
  const submissionRun = courseSubmissionRun(
    form,
    submissionIntake,
    assignmentSubmission,
  );
  const archiveRun = courseArchiveRun(form, archiveFormat);
  const rawAssignmentId = form.get("assignment_id");
  if (
    assignmentSubmission ? !uuid(rawAssignmentId) : rawAssignmentId !== null
  ) {
    invalid();
  }
  const assignmentId = rawAssignmentId === null
    ? null
    : typeof rawAssignmentId === "string"
    ? rawAssignmentId
    : invalid();

  const rawClientId = form.get("client_id");
  if (!uuid(rawClientId)) invalid();
  const scope = String(form.get("scope") ?? "personal");
  const kind = String(
    form.get("kind") ?? (scope === "room" ? "chat" : "material"),
  );
  const roomId = chatRoom ?? optionalString(form.get("room_id"));
  const jobId = optionalString(form.get("job_id"));
  const replaceId = optionalString(form.get("replace_id"));
  const ownerId = optionalString(form.get("owner_id"));
  if (
    (roomId && !uuid(roomId)) || (jobId && !uuid(jobId)) ||
    (replaceId && !uuid(replaceId)) || (ownerId && !uuid(ownerId))
  ) invalid();
  const company = rawCompany === null
    ? null
    : typeof rawCompany === "string" && uuid(rawCompany)
    ? rawCompany
    : invalid();

  const messageOnly = form.get("message_only");
  if (
    messageOnly !== null &&
    (messageOnly !== "true" || scope !== "room" || kind !== "chat" ||
      !roomId || jobId || replaceId || ownerId)
  ) invalid();
  const courseChat = form.get("course_chat");
  if (
    courseChat !== null && (courseChat !== "true" || messageOnly !== "true")
  ) {
    invalid();
  }

  const plan = (
    operation: string,
    args: Record<string, unknown>,
    mime = true,
    digest = true,
  ) => ({ operation, args, mime, digest });
  const reservation = archiveRun
    ? plan(
      archiveFormat === "h5p"
        ? "reserve_course_h5p_package"
        : "reserve_course_scorm_package",
      { p_run_id: archiveRun },
      false,
    )
    : portfolioUpload || expenseUpload
    ? plan(
      expenseUpload
        ? "reserve_expense_receipt"
        : "reserve_learning_portfolio_evidence",
      {},
    )
    : companyUpload
    ? plan(
      "reserve_organisation_contract",
      { p_organisation_id: company },
      false,
    )
    : submissionRun
    ? plan(
      assignmentSubmission
        ? "reserve_course_assignment_submission"
        : examSubmission
        ? "reserve_course_exam_submission"
        : "reserve_course_submission",
      {
        p_run_id: submissionRun,
        ...(assignmentSubmission ? { p_assignment_id: assignmentId } : {}),
      },
    )
    : attendanceSession
    ? plan("reserve_academy_attendance_pdf", {
      p_session_id: attendanceSession,
    }, false)
    : chatRoom
    ? plan("reserve_academy_course_chat_file", { p_room_id: chatRoom })
    : materialRun
    ? plan(examReservation ?? "reserve_academy_course_material", {
      p_run_id: materialRun,
    }, !examReservation)
    : messageOnly === "true"
    ? plan(
      courseChat === "true"
        ? "reserve_course_chat_document"
        : "reserve_message_document",
      { p_room_id: roomId },
      true,
      false,
    )
    : plan(
      "reserve_document",
      {
        p_scope: scope,
        p_kind: kind,
        p_room_id: roomId,
        p_job_id: jobId,
        p_replace_id: replaceId,
        p_owner_id: ownerId,
      },
      true,
      false,
    );
  const status = (
    operation: string,
    args: Record<string, unknown>,
    kind: string | null = null,
  ) => ({ operation, args, kind });
  const lookup = archiveRun
    ? archiveFormat === "h5p"
      ? status(
        "course_h5p_upload_status",
        { p_run_id: archiveRun },
        "h5p_package",
      )
      : status(
        "course_scorm_upload_status",
        { p_run_id: archiveRun },
        "scorm_package",
      )
    : portfolioUpload
    ? status(
      "learning_portfolio_evidence_upload_status",
      {},
      "portfolio_evidence",
    )
    : expenseUpload
    ? status("expense_receipt_upload_status", {}, "expense_receipt")
    : companyUpload
    ? status("organisation_contract_upload_status", {
      p_organisation_id: company,
    }, "organisation_contract")
    : submissionRun
    ? status("course_submission_status", { p_run_id: submissionRun })
    : attendanceSession
    ? status("academy_attendance_upload_status", {
      p_session_id: attendanceSession,
    })
    : materialRun
    ? status("academy_course_material_status", { p_run_id: materialRun })
    : chatRoom || courseChat === "true"
    ? status("course_chat_upload_status", { p_room_id: roomId })
    : null;
  const scan = submissionRun
    ? "course_submission_scan"
    : portfolioUpload || archiveRun
    ? "learning_upload_scan"
    : materialRun || chatRoom || attendanceSession
    ? "academy_course_material_scan"
    : null;
  return {
    reservation,
    lookup,
    scan,
    pdf: Boolean(
      examReservation || attendanceSession || kind === "invoice" ||
        companyUpload,
    ),
    submissionRun,
    clientId: rawClientId,
    kind,
  };
}
