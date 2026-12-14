import { nativeWorkerEnabled, workerRequest } from "../_shared/native.ts";

export type UploadInput = {
  company: string | null;
  companyUpload: boolean;
  materialRun: string | null;
  chatRoom: string | null;
  attendanceSession: string | null;
  submissionRun: string | null;
  archiveRun: string | null;
  assignmentId: string | null;
  clientId: string;
  scope: string;
  kind: string;
  roomId: string | null;
  jobId: string | null;
  replaceId: string | null;
  ownerId: string | null;
  messageOnly: string | null;
  courseChat: string | null;
};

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
export async function uploadInput(form: FormData, query: string) {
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
  return await workerRequest<UploadInput>(
    "files",
    "upload_input",
    JSON.stringify({ query, fields }),
  );
}
