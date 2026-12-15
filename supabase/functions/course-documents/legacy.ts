import {workerRequest} from "../_shared/native.ts";
import type {DocumentCommand, DownloadPlan} from "./handler.ts";
import type { SupabaseClient } from "npm:@supabase/supabase-js@2.119.0";

/** Legacy PostgREST lookup used only when the native files worker is disabled. */
async function retainedPath(service: SupabaseClient, version: string, sha256: string): Promise<string|null> {
  const result = await service.from("document_versions")
    .select("object_path")
    .eq("id", version).eq("status", "clean").eq("sha256", sha256)
    .maybeSingle();
  return result.error ? null : result.data?.object_path ?? null;
}

const uuid = (value: unknown): value is string =>
    typeof value === "string" &&
    /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(value);

/** Legacy Storage path and metadata decisions for grants without a Rust planner. */
export async function legacyDocumentDownload(
    body: Record<string, unknown>,
    facts: Record<string, unknown>,
    paths: {
        wikiPath?: (id: string, version: string) => Promise<string | null>;
        retainedPath?: (version: string, sha256: string) => Promise<string | null>;
        portfolioPath?: (version: string, sha256: string) => Promise<string | null>;
        submissionPath?: (course: string, version: string) => Promise<string | null>;
    },
    limits: {maxStoredDocumentBytes: number; maxSubmissionBytes: number},
): Promise<DownloadPlan | null> {
    const kind = body.kind;
    const submission = kind === "participant_submission";
    const portfolioEvidence = kind === "portfolio_evidence";
    const teachingOutline = kind === "teaching_outline";
    const retained = kind === "retained_course_file";
    const id = body.id;
    if (!uuid(id)) return null;
    const exactProtectedVersion = retained || submission || portfolioEvidence || teachingOutline;
    let exactSize: number | null = null;
    if (kind === "course_chat_attachment" || exactProtectedVersion) {
        const size = facts.size_bytes;
        const limit = submission || portfolioEvidence ? limits.maxSubmissionBytes : limits.maxStoredDocumentBytes;
        if (typeof size !== "number" || !Number.isSafeInteger(size) || size < 1 || size > limit) return null;
        exactSize = size;
    }
    let path: string | null = null;
    if (exactProtectedVersion) {
        if (!uuid(facts.version_id) || facts.version_id !== String(body.version_id).toLowerCase() ||
            typeof facts.sha256 !== "string" || !/^[a-f0-9]{64}$/.test(facts.sha256)) return null;
        path = (submission
            ? await paths.submissionPath?.(id, facts.version_id)
            : portfolioEvidence
            ? await paths.portfolioPath?.(facts.version_id, facts.sha256)
            : await paths.retainedPath?.(facts.version_id, facts.sha256)) ?? null;
    } else if (kind === "wiki_resource") {
        if (!uuid(facts.version_id) || !paths.wikiPath) return null;
        path = await paths.wikiPath(id, facts.version_id);
    } else if (typeof facts.object_path === "string") {
        path = facts.object_path;
    }
    if (kind === "course_chat_attachment" && facts.version_id !== String(body.version_id).toLowerCase()) return null;
    if (!path || typeof facts.sha256 !== "string" || !/^[a-f0-9]{64}$/.test(facts.sha256)) return null;
    return {
        path,
        sha256: facts.sha256,
        exactSize,
        mime: String(facts.mime_type ?? "application/octet-stream"),
        filename: String(facts.name ?? "course-resource"),
    };
}

export function documentInput(body: Record<string, unknown>, nativeDocumentRendering: boolean, nativeFinanceRendering = false): DocumentCommand | null {
    const kind = body.kind;
    if (typeof kind !== "string") return null;
    const submission = kind === "participant_submission";
    const portfolioEvidence = kind === "portfolio_evidence";
    const teachingOutline = kind === "teaching_outline";
    const attendance = kind === "attendance" || kind === "attendance_session";
    const retained = kind === "retained_course_file";
    let name: string, args: Record<string, unknown>;
    if (
        kind === "qualification_passport" &&
        (body.locale === "de" || body.locale === "en") &&
        Object.keys(body).every((key) => ["kind", "locale"].includes(key))
    ) {
        name = "own_qualification_passport";
        // Capture server time once. Both permission/fact reads must receive the
        // same snapshot label; the database still evaluates current expiry.
        args = {
            p_locale: body.locale, p_as_of: new Date().toISOString(),
        };
    } else if (
        attendance && uuid(body.id) &&
        (body.format === undefined || body.format === "pdf" || body.format === "csv") &&
        Object.keys(body).every((key) => ["kind", "id", "format"].includes(key))
    ) {
        name = "course_document_access";
        args = {
            p_kind: kind,
            p_id: body.id,
            ...(nativeDocumentRendering && attendance && body.format === "csv"
                ? {p_format: "csv"}
                : {}),
        };
    } else if (
        retained && uuid(body.organisation_id) && uuid(body.run_id) &&
        uuid(body.id) && uuid(body.version_id) &&
        (body.file_kind === "exam" || body.file_kind === "material") &&
        typeof body.reason === "string" &&
        body.reason.trim().length >= 8 && body.reason.trim().length <= 300 &&
        Object.keys(body).every((key) => [
            "kind", "organisation_id", "run_id", "id", "version_id", "file_kind", "reason",
        ].includes(key))
    ) {
        name = "retained_course_file_access";
        args = {
            p_organisation_id: body.organisation_id,
            p_run_id: body.run_id,
            p_file_kind: body.file_kind,
            p_file_id: body.id,
            p_version_id: body.version_id,
            p_reason: body.reason,
            p_record_access: false,
        };
    } else if (
        ["resource", "exam", "completion", "attendance_evidence"].includes(kind) &&
        uuid(body.id) &&
        Object.keys(body).every((key) => ["kind", "id"].includes(key))
    ) {
        name = "course_document_access";
        args = {p_kind: kind, p_id: body.id};
    } else if (
        kind === "course_chat_attachment" &&
        uuid(body.id) &&
        uuid(body.version_id) &&
        (
            (body.organisation_id === undefined && body.reason === undefined) ||
            (uuid(body.organisation_id) && typeof body.reason === "string" &&
                body.reason.trim().length >= 8 && body.reason.trim().length <= 300)
        ) &&
        Object.keys(body).every((key) =>
            ["kind", "id", "version_id", "organisation_id", "reason"].includes(key),
        )
    ) {
        name = "course_chat_attachment_access";
        args = {
            p_message_id: body.id,
            p_version_id: body.version_id,
            p_organisation_id: body.organisation_id ?? null,
            p_reason: body.reason ?? null,
        };
    } else if (
        kind === "wiki_resource" &&
        uuid(body.id) &&
        Object.keys(body).every((key) => ["kind", "id"].includes(key))
    ) {
        name = "wiki_attachment_access";
        args = {p_id: body.id};
    } else if (
        kind === "request_resource" &&
        uuid(body.id) &&
        uuid(body.request_id) &&
        Object.keys(body).every((key) =>
            ["kind", "id", "request_id"].includes(key),
        )
    ) {
        name = "client_request_document_access";
        args = {p_request_id: body.request_id, p_version_id: body.id};
    } else if (
        submission &&
        uuid(body.id) &&
        uuid(body.version_id) &&
        Object.keys(body).every((key) => ["kind", "id", "version_id"].includes(key))
    ) {
        name = "course_submission_access";
        args = {p_run_id: body.id, p_version_id: body.version_id};
    } else if (
        portfolioEvidence && uuid(body.id) && uuid(body.version_id) &&
        typeof body.revision === "number" && Number.isInteger(body.revision) &&
        body.revision >= 1 && body.revision <= 30 && typeof body.shared === "boolean" &&
        Object.keys(body).every((key) => ["kind", "id", "version_id", "revision", "shared"].includes(key))
    ) {
        name = "learning_portfolio_evidence_access";
        args = {p_id: body.id, p_version_id: body.version_id, p_revision: body.revision, p_shared: body.shared};
    } else if (
        teachingOutline && uuid(body.id) && uuid(body.version_id) &&
        Object.keys(body).every((key) => ["kind", "id", "version_id"].includes(key))
    ) {
        name = "course_teaching_outline_access";
        args = {p_run_id: body.id, p_version_id: body.version_id};
    } else if (
        kind === "assignment_confirmation" &&
        uuid(body.id) &&
        (body.locale === undefined || body.locale === "de" || body.locale === "en") &&
        Object.keys(body).every((key) => ["kind", "id", "locale"].includes(key))
    ) {
        name = "assignment_confirmation";
        args = {p_claim_id: body.id};
    } else if (
        kind === "earnings_statement" &&
        typeof body.from === "string" && typeof body.until === "string" &&
        /^\d{4}-\d{2}-\d{2}$/.test(body.from) &&
        /^\d{4}-\d{2}-\d{2}$/.test(body.until) &&
        (body.all === undefined || typeof body.all === "boolean") &&
        Object.keys(body).every((key) =>
            ["kind", "from", "until", "all"].includes(key),
        )
    ) {
        name = "finance_statement";
        args = {
            p_from: body.from,
            p_until: body.until,
            p_all: body.all ?? false,
        };
    } else return null;
    const renderLines = kind === "assignment_confirmation" || kind === "earnings_statement"
        ? nativeFinanceRendering
        : nativeDocumentRendering && (kind === "completion" ||
            kind === "qualification_passport" || (attendance && body.format !== "csv"));
    if (renderLines) {
        args.p_render_lines = true;
        if (kind === "assignment_confirmation" && body.locale) args.p_render_locale = body.locale;
    }
    // Do not turn private chat activity or a qualification passport into
    // an administrative surveillance record. Nothing identifying the file
    // beyond the authorised resource ID leaves this boundary.
    const journalled = [
        "resource", "exam", "wiki_resource", "request_resource",
        "attendance", "attendance_session", "attendance_evidence",
        "completion", "assignment_confirmation", "participant_submission",
        "retained_course_file",
    ].includes(kind);
    const journal = journalled ? (submission ? body.version_id : body.id) : null;
    if (journal !== null && typeof journal !== "string") return null;
    const receipt = retained ? "retained" : submission ? "submission" : "none";
    const delivery = attendance && body.format === "csv" ? "csv"
        : attendance || ["qualification_passport", "assignment_confirmation", "earnings_statement", "completion"].includes(kind)
        ? "pdf" : "storage";
    return {name, args, renderLines, receipt, journal, delivery};
}

type WorkerRpc = (name: string, args: Record<string, unknown>) => Promise<{data: unknown; error: unknown}>;

export function legacyPaths(service: SupabaseClient, workerRpc: WorkerRpc, nativeFiles: boolean) {
    return {
        wikiPath: async (id: string, version: string): Promise<string | null> => {
            const result = await workerRpc("wiki_attachment_storage_path", {p_id: id, p_version_id: version});
            return result.error || typeof result.data !== "string" ? null : result.data;
        },
        retainedPath: async (version: string, sha256: string): Promise<string | null> => {
            if (nativeFiles) return courseFilePath(version, sha256);
            return await retainedPath(service, version, sha256);
        },
        portfolioPath: async (version: string, sha256: string): Promise<string | null> => {
            const result = await workerRpc("learning_file_storage_path", {
                p_kind: "portfolio_evidence", p_version_id: version,
                p_sha256: sha256, p_run_id: null, p_round_number: null,
            });
            return result.error || typeof result.data !== "string" ? null : result.data;
        },
        submissionPath: async (course: string, version: string): Promise<string | null> => {
            const result = await workerRpc("course_submission_storage_path", {p_run_id: course, p_version_id: version});
            return result.error || typeof result.data !== "string" ? null : result.data;
        },
    };
}

async function courseFilePath(version: string, digest: string) {
  const result = await workerRequest<{ object_path: string }>(
    "files",
    "file_evidence_metadata",
    JSON.stringify({
      p_kind: "course",
      p_version_id: version,
      p_sha256: digest,
    }),
  );
  return result.error ? null : result.data?.object_path ?? null;
}
