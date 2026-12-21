/**
 * Authenticated file transfer, exact document versions and status-dependent metadata queries.
 * Complete uploads only after a server-confirmed validation response; fetch private bytes with no-store outside
 * the PWA cache.
 */
import { documentIndex } from "./document-index";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { db } from "../../lib/supabase";
import { requireOnline } from "../../lib/online";
import { saveBlob } from "../../lib/blob-download";
import {
  protectedDownloadTimeout,
  transferSessionTimeout,
  withTransferDeadline,
} from "../../lib/transfer-timeout";
import { queryOptions } from "@tanstack/react-query";
import type { Session } from "@supabase/supabase-js";
import { matchesNativeSession } from "../auth/session-cache-boundary";

import {
  assertDocumentProgress,
  InvalidDocumentCursor,
} from "./document-cursor";
import {
  cleanUploadIdentity,
  documentMetadataColumns,
  type PortalDocument,
} from "./schema";
export type { PortalDocument } from "./schema";

/** Requested file context and optional retry/replacement references; the server validates every relationship. */
export interface UploadContext {
  scope: PortalDocument["scope"];
  roomId?: string;
  jobId?: string;
  kind?: string;
  ownerId?: string;
  replaceId?: string;
  clientId?: string;
  /** Keep a selected file bound to its initiating account and optional native session. */
  expectedActor?: string;
  expectedSession?: Session;
  messageOnly?: boolean;
  /** Read scan status through the course reservation projection. */
  courseChat?: boolean;
}

/** Guide the browser file picker; the server independently checks MIME type, magic bytes and size. */
export const acceptedFiles =
  ".pdf,.png,.jpg,.jpeg,.webp,.txt,.docx,.xlsx,.pptx";
/** Early 100 MiB browser limit; the gateway additionally enforces authoritative upload bounds. */
export const maximumFileSize = 100 * 1024 * 1024;

/** Capture the native session used to authorize a transfer across asynchronous browser work. */
async function requireSession(signal?: AbortSignal) {
  requireOnline();
  const { data, error } = await withTransferDeadline(
    signal,
    transferSessionTimeout,
    () => db().auth.getSession(),
  );
  signal?.throwIfAborted();
  if (error || !data.session) throw new Error("authentication_required");
  return data.session;
}

/** Send the captured access token with the public API key on gateway requests. */
function authHeaders(accessToken: string) {
  return {
    Authorization: `Bearer ${accessToken}`,
    apikey: import.meta.env.VITE_SUPABASE_PUBLISHABLE_KEY,
  };
}

/** Use the configured backend's authenticated file gateway rather than a public Storage URL. */
const endpoint = () =>
  `${import.meta.env.VITE_SUPABASE_URL}/functions/v1/files`;

/** Upload bytes with progress capped at 95%; report 100% only after a confirmed clean server response. */
export async function uploadDocument(
  file: File,
  context: UploadContext,
  onProgress?: (percent: number) => void,
  signal?: AbortSignal,
): Promise<PortalDocument> {
  signal?.throwIfAborted();
  if (file.size < 1 || file.size > maximumFileSize)
    throw new Error("file_size");
  const form = new FormData();
  form.set("file", file);
  form.set("scope", context.scope);
  form.set(
    "kind",
    context.kind ?? (context.scope === "room" ? "chat" : "material"),
  );
  form.set("client_id", context.clientId ?? crypto.randomUUID());
  if (context.roomId) form.set("room_id", context.roomId);
  if (context.messageOnly) form.set("message_only", "true");
  if (context.courseChat) form.set("course_chat", "true");
  if (context.jobId) form.set("job_id", context.jobId);
  if (context.replaceId) form.set("replace_id", context.replaceId);
  if (context.ownerId) form.set("owner_id", context.ownerId);
  return transferUpload(
    form,
    endpoint(),
    onProgress,
    context.expectedActor,
    context.expectedSession,
    signal,
  );
}

/** Send a company PDF to its dedicated reservation, not the personal file library. */
export function uploadOrganisationContract(
  file: File,
  organisationId: string,
  clientId: string,
) {
  if (file.size < 1 || file.size > maximumFileSize)
    throw new Error("file_size");
  const form = new FormData();
  form.set("file", file);
  form.set("client_id", clientId);
  form.set("kind", "organisation_contract");
  form.set("contract_organisation_id", organisationId);
  return transferUpload(form, endpoint());
}

export const learningSubmissionMaxBytes = 10 * 1024 * 1024;

/** Reserve and scan a private file for the caller's own enrolment. */
export function uploadCourseSubmission(
  file: File,
  courseId: string,
  clientId: string,
  exam = false,
) {
  if (file.size < 1 || file.size > learningSubmissionMaxBytes)
    throw new Error("file_size");
  const form = new FormData();
  form.set("file", file);
  form.set("course_run_id", courseId);
  form.set("client_id", clientId);
  return transferUpload(
    form,
    endpoint() + (exam ? "?mode=exam-submission" : "?mode=course-submission"),
  );
}

/** Quarantine an exact version for the caller's published assignment. */
export function uploadCourseAssignmentSubmission(
  file: File,
  courseId: string,
  assignmentId: string,
  clientId: string,
) {
  if (file.size < 1 || file.size > learningSubmissionMaxBytes)
    throw new Error("file_size");
  const form = new FormData();
  form.set("file", file);
  form.set("course_run_id", courseId);
  form.set("assignment_id", assignmentId);
  form.set("client_id", clientId);
  return transferUpload(form, endpoint() + "?mode=assignment-submission");
}

/** Upload a single exact version through the assigned lecturer's course scope. */
export function uploadAcademyCourseMaterial(
  file: File,
  courseId: string,
  clientId: string,
  onProgress?: (percent: number) => void,
  expectedActor?: string,
  expectedSession?: Session,
) {
  const form = new FormData();
  form.set("file", file);
  form.set("academy_course_id", courseId);
  form.set("client_id", clientId);
  return transferUpload(
    form,
    endpoint() + "?mode=academy-material",
    onProgress,
    expectedActor,
    expectedSession,
  );
}

/** Upload one format-validated draft for a dedicated participant channel. */
export function uploadAcademyCourseChatAttachment(
  file: File,
  roomId: string,
  clientId: string,
  onProgress?: (percent: number) => void,
) {
  const form = new FormData();
  form.set("file", file);
  form.set("academy_room_id", roomId);
  form.set("client_id", clientId);
  return transferUpload(
    form,
    endpoint() + "?mode=academy-course-chat",
    onProgress,
  );
}

/** Dedicated course learning archives return only the exact version after file validation. */
export async function uploadCourseArchive(
  format: "scorm" | "h5p",
  file: File,
  run: string,
  clientId: string,
) {
  if (file.size < 4 || file.size > learningSubmissionMaxBytes)
    throw new Error("file_size");
  const form = new FormData();
  form.set("file", file);
  form.set(`${format}_course_id`, run);
  form.set("client_id", clientId);
  const document = await transferUpload(
    form,
    endpoint() + `?mode=${format}-package`,
  );
  if (document.kind !== `${format}_package` || !document.current_version_id)
    throw new Error("upload_failed");
  return document.current_version_id;
}

export function uploadCourseScormPackage(
  file: File,
  run: string,
  clientId: string,
) {
  return uploadCourseArchive("scorm", file, run, clientId);
}

/** Upload protected attendance evidence for one exact academy session. */
export function uploadAcademyAttendancePdf(
  file: File,
  session: string,
  clientId: string,
) {
  const form = new FormData();
  form.set("file", file);
  form.set("academy_session_id", session);
  form.set("client_id", clientId);
  return transferUpload(form, endpoint() + "?mode=academy-attendance");
}

/** Upload a student paper into its course-only exam reservation. */
export function uploadAcademyStudentExamPdf(
  file: File,
  courseId: string,
  clientId: string,
) {
  return uploadAcademyExamFile(
    file,
    courseId,
    clientId,
    "academy-student-exam",
  );
}

/** Upload an answer key into its distinct staff reservation. */
export function uploadAcademyAnswerKeyPdf(
  file: File,
  courseId: string,
  clientId: string,
) {
  return uploadAcademyExamFile(file, courseId, clientId, "academy-answer-key");
}

function uploadAcademyExamFile(
  file: File,
  courseId: string,
  clientId: string,
  mode: "academy-student-exam" | "academy-answer-key",
) {
  const form = new FormData();
  form.set("file", file);
  form.set("academy_course_id", courseId);
  form.set("client_id", clientId);
  return transferUpload(form, endpoint() + "?mode=" + mode);
}

/** Send portfolio evidence through authenticated validation and its dedicated reservation. */
export async function uploadPortfolioEvidence(file: File, clientId: string) {
  if (file.size < 1 || file.size > learningSubmissionMaxBytes)
    throw new Error("file_size");
  const form = new FormData();
  form.set("file", file);
  form.set("client_id", clientId);
  const document = await transferUpload(
    form,
    endpoint() + "?mode=portfolio-evidence",
  );
  if (document.kind !== "portfolio_evidence" || !document.current_version_id)
    throw new Error("upload_failed");
  return document.current_version_id;
}

/** Use the dedicated expense upload reservation and require the validated version. */
export async function uploadExpenseReceipt(
  file: File,
  clientId: string,
  actor: string,
) {
  if (file.size < 1 || file.size > learningSubmissionMaxBytes)
    throw new Error("file_size");
  const form = new FormData();
  form.set("file", file);
  form.set("client_id", clientId);
  const document = await transferUpload(
    form,
    endpoint() + "?mode=expense-receipt",
    undefined,
    actor,
  );
  if (
    document.kind !== "expense_receipt" ||
    !document.current_version_id ||
    document.owner_id !== actor
  )
    throw new Error("upload_failed");
  return document;
}

async function transferUpload(
  form: FormData,
  path: string,
  onProgress?: (percent: number) => void,
  expectedActor?: string,
  expectedSession?: Session,
  signal?: AbortSignal,
): Promise<PortalDocument> {
  signal?.throwIfAborted();
  const session = await requireSession(signal);
  signal?.throwIfAborted();
  if (
    (expectedActor && session.user.id !== expectedActor) ||
    (expectedSession && !matchesNativeSession(expectedSession, session))
  )
    throw new Error("account_changed");
  const headers = authHeaders(session.access_token);
  return await new Promise((resolve, reject) => {
    if (signal?.aborted) {
      reject(
        signal.reason ??
          new DOMException("The operation was aborted", "AbortError"),
      );
      return;
    }
    const xhr = new XMLHttpRequest();
    xhr.open("POST", path);
    xhr.timeout = 400_000;
    for (const [key, value] of Object.entries(headers))
      xhr.setRequestHeader(key, value);
    const progressTimeout = 45_000;
    const validationTimeout = 155_000;
    let timer: ReturnType<typeof setTimeout>;
    let finished = false;
    let validating = false;
    let sent = 0;
    const onAbort = () => {
      if (!finish()) return;
      xhr.abort();
      reject(
        signal?.reason ??
          new DOMException("The operation was aborted", "AbortError"),
      );
    };
    function finish() {
      if (finished) return false;
      finished = true;
      clearTimeout(timer);
      signal?.removeEventListener("abort", onAbort);
      return true;
    }
    function uploadError(
      message = "upload_failed",
      transport?: "network" | "timeout" | "invalid_response",
    ) {
      return Object.assign(new Error(message), {
        status: xhr.status >= 400 && xhr.status <= 599 ? xhr.status : undefined,
        transport,
      });
    }
    function fail(reason?: "network" | "timeout") {
      if (finish()) reject(uploadError("upload_failed", reason));
    }
    function restartTimeout(delay: number) {
      clearTimeout(timer);
      timer = setTimeout(() => {
        fail("timeout");
        xhr.abort();
      }, delay);
    }
    signal?.addEventListener("abort", onAbort, { once: true });
    // Reset the upload idle budget only when bytes move. Verification has its own budget.
    xhr.upload.onprogress = (e) => {
      if (finished || validating) return;
      if (e.loaded > sent) {
        sent = e.loaded;
        restartTimeout(progressTimeout);
      }
      if (e.lengthComputable && e.total > 0)
        onProgress?.(Math.min(95, Math.round((e.loaded / e.total) * 95)));
    };
    xhr.upload.onload = () => {
      if (finished) return;
      validating = true;
      restartTimeout(validationTimeout);
    };
    xhr.onerror = () => fail("network");
    xhr.ontimeout = () => fail("timeout");
    xhr.onabort = () => fail();
    xhr.onload = async () => {
      if (!finish()) return;
      try {
        const result = JSON.parse(xhr.responseText) as {
          document?: PortalDocument;
          error?: unknown;
        } | null;
        if (xhr.status >= 200 && xhr.status < 300) {
          if (
            !result?.document ||
            !cleanUploadIdentity.safeParse(result).success
          ) {
            reject(uploadError("upload_failed", "invalid_response"));
            return;
          }
          const kind = form.get("kind");
          if (
            form.get("scope") === "personal" &&
            (kind === "cv" || kind === "certificate") &&
            (result.document.kind !== kind ||
              result.document.scope !== "personal" ||
              result.document.owner_id !==
                (form.get("owner_id") || session.user.id))
          ) {
            reject(new Error("upload_failed"));
            return;
          }
          // Hand the exact clean version only to the same native session that sent it.
          const { data, error } = await withTransferDeadline(
            signal,
            transferSessionTimeout,
            () => db().auth.getSession(),
          );
          signal?.throwIfAborted();
          if (error || !matchesNativeSession(session, data.session)) {
            reject(new Error("account_changed"));
            return;
          }
          onProgress?.(100);
          resolve(result.document);
        } else {
          const code = result?.error;
          reject(
            uploadError(
              typeof code === "string" && /^[a-z][a-z0-9_]{0,63}$/.test(code)
                ? code
                : "upload_failed",
            ),
          );
        }
      } catch (error) {
        if (
          signal?.aborted ||
          (error instanceof Error && error.name === "AbortError")
        ) {
          reject(
            signal?.reason ??
              (error instanceof Error
                ? error
                : new DOMException("The operation was aborted", "AbortError")),
          );
          return;
        }
        reject(uploadError("upload_failed", "invalid_response"));
      }
    };
    restartTimeout(progressTimeout);
    try {
      xhr.send(form);
    } catch {
      fail();
    }
  });
}

/** Fetch authenticated gateway bytes with the exact request context and no browser cache. */
function downloadFile(
  body: Record<string, unknown>,
  caller?: AbortSignal,
  mode?: "scorm-download" | "h5p-download" | "peer-feedback-download",
  expectedSession?: Session,
): Promise<Blob> {
  return withTransferDeadline(
    caller,
    protectedDownloadTimeout,
    async (signal) => {
      const session = await requireSession(signal);
      if (expectedSession && !matchesNativeSession(expectedSession, session))
        throw new Error("account_changed");
      const path = mode ? `${endpoint()}?mode=${mode}` : endpoint();
      const response = await fetch(path, {
        method: "POST",
        headers: {
          ...authHeaders(session.access_token),
          "Content-Type": "application/json",
        },
        body: JSON.stringify(body),
        cache: "no-store",
        signal,
      });
      if (!response.ok) {
        let code = "download_failed";
        try {
          const payload: unknown = await response.json();
          if (
            payload &&
            typeof payload === "object" &&
            "error" in payload &&
            typeof payload.error === "string" &&
            /^[a-z][a-z0-9_]{0,63}$/.test(payload.error)
          )
            code = payload.error;
        } catch {
          /* safe fallback */
        }
        throw new Error(code);
      }
      const blob = await response.blob();
      signal.throwIfAborted();
      const { data, error } = await withTransferDeadline(
        signal,
        transferSessionTimeout,
        () => db().auth.getSession(),
      );
      signal.throwIfAborted();
      // A successful server response belongs to the session that sent the request.
      if (error || !matchesNativeSession(session, data.session))
        throw new Error("account_changed");
      return blob;
    },
  );
}

/** Save the exact moderated attachment under a neutral filename. */
export async function saveCoursePeerAttachment(
  run: string,
  round: number,
  version: string,
  name: string,
) {
  const blob = await downloadFile(
    {
      action: "course_peer_feedback_download",
      run_id: run,
      round,
      version_id: version,
    },
    undefined,
    "peer-feedback-download",
  );
  saveBlob(blob, name);
}

/** Fetch the same validated bytes after a live learner or staff grant. */
export function downloadCourseScormPackage(
  run: string,
  version: string,
  signal: AbortSignal,
) {
  return downloadCourseArchive("scorm", run, version, signal);
}

/** Download only the clean published archive authorized for the active account. */
export function downloadCourseArchive(
  format: "scorm" | "h5p",
  run: string,
  version: string,
  signal: AbortSignal,
) {
  return downloadFile(
    { action: `course_${format}_download`, run_id: run, version_id: version },
    signal,
    `${format}-download`,
  );
}

/** Check the private source library without retrieving document bytes. */
export async function jobSourceAvailable(
  jobId: string,
  sourceId: string,
  signal: AbortSignal,
) {
  try {
    await downloadFile(
      { action: "job_source_available", job_id: jobId, source_id: sourceId },
      signal,
    );
    return true;
  } catch (error) {
    if (
      error instanceof Error &&
      ["access_denied", "file_not_found"].includes(error.message)
    )
      return false;
    throw error;
  }
}

/** Save the verified original associated with an authorized job. */
export async function saveJobSource(
  jobId: string,
  sourceId: string,
  name: string,
) {
  const blob = await downloadFile({
    action: "job_source_download",
    job_id: jobId,
    source_id: sourceId,
  });
  saveBlob(blob, name);
}

/** Show actionable gateway failures without displaying provider messages. */
export function downloadError(error: unknown) {
  const code = error instanceof Error ? error.message : "";
  switch (code) {
    case "file_not_found":
    case "file_not_clean":
    case "download_unavailable":
      return code;
    case "access_denied":
      return "download_access_denied";
    case "authentication_required":
    case "account_changed":
      return "download_sign_in";
    default:
      return "error";
  }
}

/** Download the selected version so replacement cannot silently substitute newer bytes. */
export async function downloadDocument(
  id: string,
  versionId?: string | null,
  signal?: AbortSignal,
  expectedSession?: Session,
) {
  if (versionId === null) throw new Error("file_not_clean");
  return downloadFile(
    { action: "download", id, version_id: versionId },
    signal,
    undefined,
    expectedSession,
  );
}

/** Download through the qualification binding, preserving its separately authorized exact version. */
export async function saveQualificationEvidence(
  evidenceId: string,
  name: string,
) {
  const blob = await downloadFile({
    action: "qualification_evidence_download",
    evidence_id: evidenceId,
  });
  saveBlob(blob, name);
}

/** Review one pending contract without granting general access to personal files. */
export async function saveContractReview(
  userId: string,
  versionId: string,
  name: string,
) {
  saveBlob(
    await downloadFile({
      action: "contract_review_download",
      user_id: userId,
      version_id: versionId,
    }),
    name,
  );
}

/** Save only the company-specific PDF authorized by the authenticated file gateway. */
export async function saveOrganisationContract(
  organisationId: string,
  documentId: string,
  name: string,
  signal?: AbortSignal,
) {
  const blob = await downloadFile(
    {
      action: "organisation_contract_download",
      organisation_id: organisationId,
      id: documentId,
    },
    signal,
  );
  saveBlob(blob, name);
}

/** Save an exact receipt through the expense-specific reader. */
export async function saveExpenseReceipt(
  expenseId: string,
  versionId: string,
  filename: string,
) {
  const blob = await downloadFile({
    action: "expense_receipt_download",
    expense_id: expenseId,
    version_id: versionId,
  });
  saveBlob(blob, filename);
}

/** Download reviewed document bytes, then dispose the temporary browser URL. */
export async function saveDownload(
  id: string,
  name: string,
  versionId?: string | null,
) {
  const blob = await downloadDocument(id, versionId);
  saveBlob(blob, name);
}

// Scan progress is temporary; settled metadata does not need a request for every
// attachment every five seconds. Focus/reconnect and mutation invalidation still
// revalidate immediately, and every byte download keeps its server access check.
/** Weak query-lifetime scan timestamps, without a second cache of private document data. */
const scanWindows = new WeakMap<
  object,
  { signature: string; started: number }
>();

class InvalidDocumentPage extends Error {
  constructor() {
    super("invalid_document_page");
  }
}

// A different or deleted record can never validate a previously captured file.
export function isDocumentAccessRejected(error: unknown) {
  return (
    error instanceof InvalidDocumentPage || isDatabasePermissionDenied(error)
  );
}

/** Poll pending scans quickly for at most two minutes, then return to the slower metadata interval. */
function documentRefreshInterval(
  query: object,
  files:
    | readonly Pick<PortalDocument, "id" | "status" | "current_version_id">[]
    | undefined,
  error: unknown,
) {
  if (isDocumentAccessRejected(error)) return false;
  const pending = !error
    ? files?.filter((file) => ["quarantined", "scanning"].includes(file.status))
    : undefined;
  if (!pending?.length) {
    scanWindows.delete(query);
    return 60000;
  }
  const signature = JSON.stringify(
    pending
      .map((file) => [file.id, file.status, file.current_version_id] as const)
      .sort((a, b) => a[0].localeCompare(b[0])),
  );
  let window = scanWindows.get(query);
  if (window?.signature !== signature) {
    window = { signature, started: Date.now() };
    scanWindows.set(query, window);
  }
  // An interrupted worker can leave a pending row behind. Bound fast polling
  // to two minutes per observed scan state, then retain the normal slow check.
  // The weak key follows the real query lifecycle, without a second data cache.
  return Date.now() - window.started < 120000 ? 3000 : 60000;
}

/** Read documents through the native client, propagate access/read failures and scope cached data to the actor and requested resource. */
export const documentQuery = (actor: string, id: string) =>
  queryOptions({
    queryKey: ["document", actor, id],
    queryFn: async ({ signal }) => {
      const indexed = await documentIndex("documents", { ids: [id] }, signal);
      if (import.meta.env.PORTAL_STORAGE_ONLY || indexed !== undefined) {
        if (
          !Array.isArray(indexed) ||
          indexed.length > 1 ||
          indexed.some((item) => item?.id !== id || item.deleted_at !== null)
        )
          throw new InvalidDocumentPage();
        return indexed[0] ?? null;
      }
      const { data, error } = await db()
        .from("documents")
        .select<string, PortalDocument>(documentMetadataColumns)
        .eq("id", id)
        .abortSignal(signal)
        .maybeSingle();
      if (error) throw error;
      if (data && (data.id !== id || data.deleted_at !== null))
        throw new InvalidDocumentPage();
      return data as PortalDocument | null;
    },
    staleTime: 15000,
    retry: (attempt, error) => !isDocumentAccessRejected(error) && attempt < 1,
    refetchInterval: (query) =>
      query.state.data === null
        ? false
        : documentRefreshInterval(
            query,
            query.state.data ? [query.state.data] : undefined,
            query.state.error,
          ),
  });
/** Read documents through the native client, propagate access/read failures and scope cached data to the actor and requested resource. */
export const documentsQuery = (
  actor: string,
  owner?: string,
  kind?: string,
  job?: string,
) =>
  queryOptions({
    queryKey: ["documents", actor, owner ?? "", kind ?? "", job ?? ""],
    queryFn: async ({ signal }) => {
      const size = 250;
      const documents: PortalDocument[] = [];
      const seen = new Set<string>();
      for (;;) {
        signal.throwIfAborted();
        const cursor = documents.at(-1);
        let page = await documentIndex(
          "page",
          {
            owner: owner || undefined,
            kind: kind || undefined,
            job: job || undefined,
            before_at: cursor?.created_at,
            before_id: cursor?.id,
          },
          signal,
        );
        if (!import.meta.env.PORTAL_STORAGE_ONLY && page === undefined) {
          const query = db()
            .from("documents")
            .select<string, PortalDocument>(documentMetadataColumns)
            .is("deleted_at", null)
            .order("created_at", { ascending: false })
            .order("id", { ascending: false });
          if (owner) query.eq("owner_id", owner);
          if (kind) query.eq("kind", kind);
          if (job) query.eq("job_id", job);
          // Keep the database instant unchanged so versions created in the same
          // millisecond remain available across the REST response limit.
          if (cursor) {
            query
              .lte("created_at", cursor.created_at)
              .or(`created_at.lt.${cursor.created_at},id.lt.${cursor.id}`);
          }
          const { data, error } = await query
            .range(0, size - 1)
            .abortSignal(signal);
          signal.throwIfAborted();
          if (error) throw error;
          page = data ?? [];
        }
        if (!Array.isArray(page) || page.length > size)
          throw new InvalidDocumentPage();
        const first = page[0];
        if (first && cursor) {
          if (
            !first.id ||
            first.deleted_at !== null ||
            (owner && first.owner_id !== owner) ||
            (kind && first.kind !== kind) ||
            ((kind === "cv" || kind === "certificate") &&
              first.scope !== "personal") ||
            (job &&
              (first.job_id !== job ||
                first.kind !== "material" ||
                (first.scope !== "job_before" && first.scope !== "job_after")))
          )
            throw new InvalidDocumentPage();
          assertDocumentProgress(
            { at: cursor.created_at, id: cursor.id },
            { at: first.created_at, id: first.id },
          );
        }
        for (const item of page) {
          if (
            !item?.id ||
            item.deleted_at !== null ||
            (owner && item.owner_id !== owner) ||
            (kind && item.kind !== kind) ||
            ((kind === "cv" || kind === "certificate") &&
              item.scope !== "personal") ||
            (job &&
              (item.job_id !== job ||
                item.kind !== "material" ||
                (item.scope !== "job_before" && item.scope !== "job_after")))
          )
            throw new InvalidDocumentPage();
          if (seen.has(item.id))
            throw new InvalidDocumentCursor("duplicate_document");
          seen.add(item.id);
        }
        const last = page.at(-1);
        if (last && page.length === size)
          assertDocumentProgress(
            { at: first.created_at, id: first.id },
            { at: last.created_at, id: last.id },
          );
        documents.push(...page);
        if (page.length < size) return documents;
      }
    },
    retry: (attempt, error) =>
      !(error instanceof InvalidDocumentCursor) &&
      !isDocumentAccessRejected(error) &&
      attempt < 1,
    refetchInterval: (query) =>
      documentRefreshInterval(query, query.state.data, query.state.error),
  });
