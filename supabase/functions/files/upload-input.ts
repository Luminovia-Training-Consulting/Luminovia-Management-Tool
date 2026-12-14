import { nativeWorkerEnabled, workerRequest } from "../_shared/native.ts";

// Only these caller-scoped operations may be dispatched by the upload gateway.
const uploadReservations = new Set([
  "reserve_academy_answer_key_pdf",
  "reserve_academy_attendance_pdf",
  "reserve_academy_course_chat_file",
  "reserve_academy_course_material",
  "reserve_academy_student_exam_pdf",
  "reserve_course_assignment_submission",
  "reserve_course_chat_document",
  "reserve_course_exam_submission",
  "reserve_course_h5p_package",
  "reserve_course_scorm_package",
  "reserve_course_submission",
  "reserve_document",
  "reserve_expense_receipt",
  "reserve_learning_portfolio_evidence",
  "reserve_message_document",
  "reserve_organisation_contract",
]);

const uploadLookups = new Set([
  "academy_attendance_upload_status",
  "academy_course_material_status",
  "course_chat_upload_status",
  "course_h5p_upload_status",
  "course_scorm_upload_status",
  "course_submission_status",
  "expense_receipt_upload_status",
  "learning_portfolio_evidence_upload_status",
  "organisation_contract_upload_status",
]);
const uploadScans = new Set([
  "learning_upload_scan",
  "course_submission_scan",
  "academy_course_material_scan",
]);

export type UploadInput = {
  expectedMime?: string | null;
  reservation: {
    operation: string;
    args: Record<string, unknown>;
    mime: boolean;
    digest: boolean;
  };
  lookup: {
    operation: string;
    args: Record<string, unknown>;
    kind: string | null;
  } | null;
  scan: string | null;
  pdf: boolean;
  submissionRun: string | null;
  clientId: string;
  kind: string;
};

// Fail closed if a worker and gateway from different releases disagree.
// Never interpret an unknown scoped reservation as a general document.
export function validUploadPlan(input: UploadInput, scoped: boolean) {
  const { reservation, lookup, scan } = input;
  return !!reservation && uploadReservations.has(reservation.operation) &&
    typeof reservation.mime === "boolean" &&
    typeof reservation.digest === "boolean" &&
    typeof input.pdf === "boolean" &&
    (!scoped || !!lookup) &&
    (!reservation.digest || !!lookup) &&
    (lookup === null || uploadLookups.has(lookup?.operation)) &&
    (scan === null || (reservation.digest && uploadScans.has(scan)));
}

// Send only recognized metadata to the worker. A file is represented by
// null, never its contents. Retain unexpected keys for strict intake checks.
const metadata = new Set([
  "kind",
  "scope",
  "client_id",
  "room_id",
  "job_id",
  "replace_id",
  "owner_id",
  "message_only",
  "course_chat",
  "contract_organisation_id",
  "academy_course_id",
  "academy_room_id",
  "academy_session_id",
  "course_run_id",
  "assignment_id",
  "scorm_course_id",
  "h5p_course_id",
]);
export async function uploadInput(
  form: FormData,
  query: string,
  name: string,
  declared: string,
) {
  if (form.getAll("file").length !== 1 || !(form.get("file") instanceof File)) {
    return { data: null, error: null };
  }
  if (!nativeWorkerEnabled("files")) {
    const { legacyUpload } = await import("./upload-legacy.ts");
    return { data: legacyUpload(form, query), error: null };
  }
  const fields: [string, string | null][] = [];
  for (const [key, value] of form.entries()) {
    if (key === "file" && typeof value === "string") {
      return { data: null, error: null };
    }
    if (typeof value !== "string" && key !== "file") {
      return { data: null, error: null };
    }
    if (typeof value === "string" && metadata.has(key) && value.length > 512) {
      return { data: null, error: null };
    }
    fields.push([
      key,
      typeof value !== "string" ? null : metadata.has(key) ? value : "",
    ]);
  }
  const result = await workerRequest<UploadInput>(
    "files",
    "upload_input",
    JSON.stringify({ query, fields, name, declared }),
  );
  if (
    result.data && result.data.expectedMime !== null &&
    typeof result.data.expectedMime !== "string"
  ) {
    throw new Error("upload_failed");
  }
  return result;
}
