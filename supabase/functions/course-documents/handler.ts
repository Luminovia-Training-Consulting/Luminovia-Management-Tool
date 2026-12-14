/** Protected document boundary: exact caller/origin, finite inputs and current
 * authorization after rendering, private byte access and download receipts. */
import {readMatchingFileBytes, sha256FileHex, webFileBytes} from "../_shared/file-bytes.ts";
import {boundedBytes, boundedJson, RequestBodyTooLarge} from "../_shared/bounded-body.ts";
import {academyPdfBrand} from "./brand.ts";

interface Dependencies {
    origins: string[];
    authenticate: (token: string) => Promise<boolean | string>;
    recordDownload?: (actor: string, resource: string) => Promise<void>;
    rpc: (
        token: string,
        name: string,
        args: Record<string, unknown>,
    ) => Promise<{ data: Record<string, unknown> | null; error: unknown }>;
    download: (path: string) => Promise<ReadableStream<Uint8Array>>;
    wikiPath?: (id: string, version: string) => Promise<string | null>;
    retainedPath?: (version: string, sha256: string) => Promise<string | null>;
    portfolioPath?: (version: string, sha256: string) => Promise<string | null>;
    submissionPath?: (course: string, version: string) => Promise<string | null>;
    render: (kind: string, facts: Record<string, unknown>) => Promise<Uint8Array>;
    nativeDocumentRendering?: boolean;
    nativeFinanceRendering?: boolean;
}

const uuid = (value: unknown): value is string =>
    typeof value === "string" &&
    /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(value);
const maxStoredDocumentBytes = 100 * 1024 * 1024;
const maxSubmissionBytes = 10 * 1024 * 1024;

/** Older grants carry a digest without an exact size. Stop at the existing Storage ceiling. */
async function readLegacyDocument(stream: ReadableStream<Uint8Array>, digest: string) {
    try {
        const bytes = await boundedBytes({headers: new Headers(), body: stream}, maxStoredDocumentBytes);
        return await sha256FileHex(bytes) === digest ? bytes : null;
    } catch (error) {
        if (error instanceof RequestBodyTooLarge) return null;
        throw error;
    }
}

export function createCourseDocumentHandler(dependencies: Dependencies) {
    return async (request: Request): Promise<Response> => {
        const origin = request.headers.get("origin") ?? "";
        const headers: Record<string, string> = {
            "Cache-Control": "no-store, private",
            Pragma: "no-cache",
            Vary: "Origin",
            "X-Content-Type-Options": "nosniff",
            "Referrer-Policy": "no-referrer",
        };
        const json = (status: number, error: string) =>
            new Response(JSON.stringify({error}), {
                status,
                headers: {...headers, "Content-Type": "application/json"},
            });
        if (!dependencies.origins.includes(origin)) {
            return json(403, "origin_not_allowed");
        }
        Object.assign(headers, {
            "Access-Control-Allow-Origin": origin,
            "Access-Control-Allow-Headers":
                "authorization,apikey,content-type,x-client-info",
            "Access-Control-Allow-Methods": "POST, OPTIONS",
            "Access-Control-Expose-Headers": "Content-Disposition",
        });
        if (request.method === "OPTIONS") {
            return new Response(null, {status: 204, headers});
        }
        if (request.method !== "POST") return json(405, "method_not_allowed");
        const token = /^Bearer (\S+)$/.exec(
            request.headers.get("authorization") ?? "",
        )?.[1];
        if (!token) return json(401, "authentication_required");
        try {
            if (!(await dependencies.authenticate(token))) {
                return json(401, "authentication_required");
            }
            let raw: unknown;
            try {
                raw = await boundedJson(request, 4096);
            } catch {
                return json(400, "invalid_request");
            }
            if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
                return json(400, "invalid_request");
            }
            const body = raw as Record<string, unknown>;
            const kind = body.kind;
            if (typeof kind !== "string") return json(400, "invalid_request");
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
                    ...(dependencies.nativeDocumentRendering && attendance && body.format === "csv"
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
            } else return json(400, "invalid_request");
            const nativeLines = kind === "assignment_confirmation" || kind === "earnings_statement"
                ? dependencies.nativeFinanceRendering
                : dependencies.nativeDocumentRendering && (kind === "completion" ||
                    kind === "qualification_passport" || (attendance && body.format !== "csv"));
            if (nativeLines) {
                args.p_render_lines = true;
                if (kind === "assignment_confirmation" && body.locale) args.p_render_locale = body.locale;
            }
            const first = await dependencies.rpc(token, name, args);
            if (first.error || !first.data) return json(403, "document_unavailable");
            if (kind === "attendance_session" &&
                (first.data.report_scope !== "session" ||
                    !Array.isArray(first.data.sessions) || first.data.sessions.length !== 1 ||
                    first.data.sessions[0]?.id !== String(body.id).toLowerCase())) {
                return json(403, "document_unavailable");
            }
            if (nativeLines ? (!Array.isArray(first.data.render_lines) || !first.data.render_lines.length ||
                !first.data.render_lines.every((line) => typeof line === "string"))
                : Object.hasOwn(first.data, "render_lines")) {
                return json(403, "document_unavailable");
            }
            const passport = first.data.data as Record<string, unknown> | undefined;
            if (kind === "qualification_passport" && dependencies.nativeDocumentRendering &&
                (passport?.type !== "qualification_passport" ||
                    passport?.locale !== body.locale || typeof first.data.hash !== "string" ||
                    !/^[a-f0-9]{64}$/.test(first.data.hash))) {
                return json(403, "document_unavailable");
            }
            const renderKind = attendance ? "attendance" : kind;
            const brandPrefix = academyPdfBrand(renderKind, first.data) ? "course" : "luminovia";
            let bytes: Uint8Array,
                mime = "application/pdf",
                filename = `${brandPrefix}-${kind}.pdf`;
            if (
                kind === "resource" || kind === "attendance_evidence" ||
                kind === "exam" ||
                kind === "request_resource" ||
                kind === "wiki_resource" ||
                kind === "course_chat_attachment" || retained || submission || portfolioEvidence || teachingOutline
            ) {
                const fileId = body.id;
                if (!uuid(fileId)) return json(403, "document_unavailable");
                const exactProtectedVersion = retained || submission || portfolioEvidence || teachingOutline;
                let exactSize: number | undefined;
                if (kind === "course_chat_attachment" || exactProtectedVersion) {
                    const size = first.data.size_bytes;
                    const limit = submission || portfolioEvidence ? maxSubmissionBytes : maxStoredDocumentBytes;
                    if (typeof size !== "number" || !Number.isSafeInteger(size) || size < 1 || size > limit) {
                        return json(403, "document_unavailable");
                    }
                    exactSize = size;
                }
                let objectPath: string | null = null;
                if (exactProtectedVersion) {
                    if (!uuid(first.data.version_id) ||
                        first.data.version_id !== String(body.version_id).toLowerCase() ||
                        typeof first.data.sha256 !== "string" || !/^[a-f0-9]{64}$/.test(first.data.sha256)) {
                        return json(403, "document_unavailable");
                    }
                    objectPath = (submission
                        ? await dependencies.submissionPath?.(fileId, first.data.version_id)
                        : portfolioEvidence
                        ? await dependencies.portfolioPath?.(first.data.version_id, first.data.sha256)
                        : await dependencies.retainedPath?.(first.data.version_id, first.data.sha256)) ?? null;
                } else if (kind === "wiki_resource") {
                    if (!uuid(first.data.version_id) || !dependencies.wikiPath)
                        return json(403, "document_unavailable");
                    objectPath = await dependencies.wikiPath(fileId, first.data.version_id);
                } else if (typeof first.data.object_path === "string") {
                    objectPath = first.data.object_path;
                }
                if (
                    kind === "course_chat_attachment" &&
                    first.data.version_id !== String(body.version_id).toLowerCase()
                ) {
                    return json(403, "document_unavailable");
                }
                if (!objectPath || typeof first.data.sha256 !== "string")
                    return json(403, "document_unavailable");
                const stream = await dependencies.download(objectPath);
                const verified = exactSize === undefined
                    ? await readLegacyDocument(stream, first.data.sha256)
                    : await readMatchingFileBytes(stream, exactSize, first.data.sha256);
                if (!verified) return json(503, "document_integrity_failed");
                bytes = verified;
                mime = String(first.data.mime_type ?? "application/octet-stream");
                filename = String(first.data.name ?? "course-resource")
                    .replace(/[^A-Za-z0-9._-]/g, "_")
                    .slice(0, 120);
            } else if (attendance && body.format === "csv") {
                if (first.data.report_scope !== "session") return json(403, "document_unavailable");
                if (dependencies.nativeDocumentRendering) {
                    if (typeof first.data.csv !== "string" || !first.data.csv.startsWith("\uFEFF") ||
                        typeof first.data.facts_sha256 !== "string" || !/^[a-f0-9]{64}$/.test(first.data.facts_sha256)) {
                        return json(403, "document_unavailable");
                    }
                    bytes = new TextEncoder().encode(first.data.csv);
                } else {
                    const {renderAttendanceCsv} = await import("./attendance-csv.ts");
                    bytes = renderAttendanceCsv(first.data);
                }
                mime = "text/csv; charset=utf-8";
                filename = `${brandPrefix}-attendance-${body.id}.csv`;
            } else {
                const locale = kind === "assignment_confirmation" && (body.locale === "de" || body.locale === "en")
                    ? body.locale : null;
                bytes = await dependencies.render(renderKind, locale ? {...first.data, locale} : first.data);
                if (locale) filename = locale === "de" ? "luminovia-auftragsbestaetigung.pdf" : "luminovia-assignment-confirmation.pdf";
            }
            // Re-check actual Auth and current database membership after potentially
            // slow storage/font work. Facts changing during rendering fail closed.
            const actor = await dependencies.authenticate(token);
            if (!actor) {
                return json(403, "document_unavailable");
            }
            const finalArgs = retained ? {...args, p_record_access: true}
                : submission ? {...args, p_record: true} : args;
            const preparedFacts = JSON.stringify(first.data);
            const final = await dependencies.rpc(token, name, finalArgs);
            if (
                final.error ||
                !final.data ||
                JSON.stringify(final.data) !== preparedFacts
            ) {
                return json(403, "document_changed_or_revoked");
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
            const resource = submission ? body.version_id : body.id;
            if (journalled && dependencies.recordDownload) {
                if (!uuid(actor) || !uuid(resource)) return json(503, "document_unavailable");
                await dependencies.recordDownload(actor, resource);
                // The receipt is another asynchronous boundary. Read the
                // same grant without repeating any resource-specific audit.
                if (await dependencies.authenticate(token) !== actor) {
                    return json(403, "document_changed_or_revoked");
                }
                const current = await dependencies.rpc(token, name, args);
                if (current.error || !current.data || JSON.stringify(current.data) !== preparedFacts) {
                    return json(403, "document_changed_or_revoked");
                }
            }
            return new Response(webFileBytes(bytes), {
                status: 200,
                headers: {
                    ...headers,
                    "Content-Type": mime,
                    "Content-Disposition": `attachment; filename="${filename}"`,
                },
            });
        } catch (error) {
            if (error instanceof Error && error.message === "unsupported_glyph") {
                return json(422, "unsupported_glyph");
            }
            return json(503, "document_unavailable");
        }
    };
}
