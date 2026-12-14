/**
 * Account-management HTTP contract. Business RPCs use the caller's bearer token;
 * injected invitation and confirmed-deletion adapters hold server privileges.
 */
import {boundedJson} from "../_shared/bounded-body.ts";
import {definiteInvitationRejection} from "../_shared/invitation-delivery-rejection.ts";
import type {RequestDiagnostic} from "../_shared/request-logging.ts";
import type {DeletionResult} from "./deletion-worker.ts";

export const roles = [
    "admin",
    "management",
    "senior_lecturer",
    "lecturer",
    "client",
    "participant",
    "guest",
] as const;
// Allowed target roles are input values, not evidence of the caller's authority.
export type AccountRole = (typeof roles)[number];
type ProvisionedRole = AccountRole;

// Validated invitation request with a durable retry key and optional organization binding.
export interface Invitation<Role = AccountRole> {
    email: string;
    display_name: string;
    role: Role;
    organisation_id: string | null;
    idempotency_key: string;
}

// Bounded RPC result; do not expose internal database errors to HTTP clients.
interface RpcResult {
    data: unknown;
    error?: { code?: string; details?: string | null } | null;
}

// Separate caller-scoped database operations from server-only delivery/completion privileges.
export interface AccountDependencies {
    origins: string[];
    appOrigin: string;
    invitationsEnabled: boolean;
    normalizeInvitation?: <T>(kind: "account" | "participant", input: unknown) => Promise<T | null>;
    authenticate: (token: string) => Promise<boolean>;
    authenticateAcademy?: (token: string) => Promise<boolean>;
    resolveAcademyActor?: (token: string) => Promise<string | null>;
    rpc: (
        token: string,
        name: string,
        args?: Record<string, unknown>,
    ) => Promise<RpcResult>;
    privilegedRpc?: (
        name: string,
        args?: Record<string, unknown>,
    ) => Promise<RpcResult>;
    sendInvitation: (
        invitation: Invitation<ProvisionedRole>,
        redirect: string,
    ) => Promise<string>;
    createAccount?: (
        account: Invitation<ProvisionedRole> & { password: string },
    ) => Promise<string>;
    sendAccountAccess?: (email: string) => Promise<void>;
    completeAccount?: (
        id: string,
        userId: string | null,
        success: boolean,
    ) => Promise<void>;
    removeCreatedAccount?: (id: string) => Promise<void>;
    completeInvitation: (
        id: string,
        userId: string | null,
        displayName: string,
        success: boolean,
    ) => Promise<void>;
    rejectInvitationDelivery?: (id: string, definite: boolean) => Promise<void>;
    executeDeletion?: (
        token: string,
        operationId: string,
    ) => Promise<DeletionResult>;
    openapi: unknown;
    /** The static account contract belongs to the current internal edition. */
    canPublishOpenApi?: () => Promise<boolean>;
}

async function normalizedInvitation<T>(
    deps: AccountDependencies,
    kind: "account" | "participant",
    value: unknown,
    legacy: (input: unknown) => T | null,
): Promise<T | null> {
    // Password-bearing payloads are never sent through the identity worker.
    if (object(value) && Object.hasOwn(value, "password")) return null;
    return deps.normalizeInvitation
        ? await deps.normalizeInvitation<T>(kind, value)
        : legacy(value);
}

// Validate an input UUID's format; a valid identifier grants no access.
const uuid = (value: unknown): value is string =>
    typeof value === "string" &&
    /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(value);

// Accept only JSON objects as payloads; arrays and null do not satisfy the field contract.
function object(value: unknown): value is Record<string, unknown> {
    return !!value && typeof value === "object" && !Array.isArray(value);
}

function validAccountPassword(value: unknown): value is string {
    return typeof value === "string" &&
        value.length >= 8 && value.length <= 128 &&
        /[A-Z]/.test(value) && /[a-z]/.test(value) && /[0-9]/.test(value) &&
        /[!@#$%^&*()_+\-=\[\]{}|;:,.<>?\/]/.test(value) && !/[\x00-\x1f\x7f]/.test(value);
}

// Normalize the allowed invitation payload and bind client accounts to one valid organization.
export function parseInvitation(value: unknown): Invitation | null {
    if (
        !object(value) ||
        Object.keys(value).some(
            (key) =>
                ![
                    "email",
                    "display_name",
                    "role",
                    "organisation_id",
                    "idempotency_key",
                ].includes(key),
        )
    ) {
        return null;
    }
    const {
        email,
        display_name = "",
        role = "lecturer",
        organisation_id = null,
        idempotency_key,
    } = value;
    if (
        typeof email !== "string" ||
        email.trim().length > 254 ||
        !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email.trim()) ||
        typeof display_name !== "string" ||
        display_name.length > 120 ||
        !roles.includes(role as AccountRole) ||
        !uuid(idempotency_key) ||
        (organisation_id !== null && !uuid(organisation_id)) ||
        (role !== "client" && organisation_id !== null)
    ) {
        return null;
    }
    return {
        email: email.trim().toLowerCase(),
        display_name: display_name.trim(),
        role: role as AccountRole,
        organisation_id: organisation_id as string | null,
        idempotency_key,
    };
}

/** Accept only the company-scoped participant invitation contract; role is fixed server-side. */
export function parseCompanyParticipantInvitation(
    value: unknown,
): (Invitation<"participant"> & {class_id?: string}) | null {
    if (
        !object(value) ||
        Object.keys(value).some(
            (key) =>
                !["email", "display_name", "organisation_id", "class_id", "idempotency_key"].includes(key),
        )
    )
        return null;
    const {email, display_name, organisation_id, class_id, idempotency_key} = value;
    if (
        typeof email !== "string" ||
        email.trim().length > 254 ||
        !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email.trim()) ||
        typeof display_name !== "string" ||
        display_name.trim().length < 1 ||
        display_name.trim().length > 120 ||
        !uuid(organisation_id) ||
        (class_id !== undefined && !uuid(class_id)) ||
        !uuid(idempotency_key)
    )
        return null;
    return {
        email: email.trim().toLowerCase(),
        display_name: display_name.trim(),
        role: "participant",
        organisation_id,
        ...(class_id === undefined ? {} : {class_id}),
        idempotency_key,
    };
}

// Require the JSON media type before reading at most 16 KiB of account input.
function body(request: Request): Promise<unknown> {
    if (request.headers.get("content-type")?.split(";", 1)[0].trim().toLowerCase() !== "application/json") {
        throw new Error("json_required");
    }
    return boundedJson(request, 16 * 1024);
}

/** Only a claimed, tenant-bound native dispatch may start a company invitation. */
async function deliverCompanyInvitation(
    deps: AccountDependencies,
    requestId: string,
    diagnostic: RequestDiagnostic,
): Promise<"sent" | "failed" | "in_progress"> {
    if (!deps.privilegedRpc) return "in_progress";
    const claimed = await deps.privilegedRpc("claim_company_participant_invitation", {p_request_id: requestId});
    const delivery = object(claimed.data) ? claimed.data : null;
    if (claimed.error) {
        diagnostic("warn", "company_invitation_claim_failed");
        return "in_progress";
    }
    if (!delivery || delivery.deliver !== true ||
        !uuid(delivery.invitation_id) || !uuid(delivery.organisation_id) ||
        typeof delivery.email !== "string" || typeof delivery.display_name !== "string" ||
        !uuid(delivery.idempotency_key) || delivery.role !== "participant") {
        diagnostic("info", "company_invitation_delivery_deferred");
        return "in_progress";
    }
    const invitation: Invitation<"participant"> = {
        email: delivery.email,
        display_name: delivery.display_name,
        role: "participant",
        organisation_id: delivery.organisation_id,
        idempotency_key: delivery.idempotency_key,
    };
    const finish = (success: boolean) => deps.privilegedRpc!("finish_company_participant_invitation", {
        p_request_id: requestId,
        p_success: success,
    });
    let userId: string;
    try {
        userId = await deps.sendInvitation(invitation, new URL("/auth/callback", deps.appOrigin).toString());
    } catch (error) {
        const rejected = definiteInvitationRejection(error);
        diagnostic("warn", rejected ? "company_invitation_rejected" : "company_invitation_provider_uncertain");
        try {
            if (deps.rejectInvitationDelivery) {
                await deps.rejectInvitationDelivery(delivery.invitation_id, rejected);
            } else {
                await deps.completeInvitation(delivery.invitation_id, null, invitation.display_name, false);
            }
            const receipt = await finish(false);
            if (!receipt.error) {
                diagnostic("info", "company_invitation_failure_recorded");
                return "failed";
            }
        } catch {
            // A database error must leave the durable claim closed to repetition.
        }
        diagnostic("warn", "company_invitation_receipt_failed");
        return "in_progress";
    }
    diagnostic("info", "company_invitation_provider_accepted");
    try {
        await deps.completeInvitation(delivery.invitation_id, userId, invitation.display_name, true);
        const receipt = await finish(true);
        if (!receipt.error) {
            diagnostic("info", "company_invitation_sent_recorded");
            return "sent";
        }
    } catch {
        // Provider acceptance is already possible; do not mark a pre-send rejection.
    }
    diagnostic("warn", "company_invitation_receipt_failed");
    return "in_progress";
}

// Map methods/payloads to caller-scoped RPCs and translate database failures into stable HTTP errors without internal details.
export function createAccountHandler(deps: AccountDependencies) {
    async function accessMail(
        diagnostic: RequestDiagnostic,
        email: string,
        creationId?: string,
    ): Promise<{access_email?: "requested" | "failed"}> {
        if (!deps.sendAccountAccess) return {};
        let requested = false;
        try {
            await deps.sendAccountAccess(email);
            requested = true;
            diagnostic("info", "access_mail_requested");
        } catch {
            // The account has committed independently of requesting the email.
            diagnostic("warn", "access_mail_request_failed");
        }
        if (creationId && deps.privilegedRpc) {
            try {
                const result = await deps.privilegedRpc("_record_account_access_mail", {
                    p_creation_id: creationId,
                    p_requested: requested,
                });
                if (result.error) {
                    diagnostic("warn", "access_mail_audit_failed");
                } else {
                    diagnostic("info", "access_mail_audit_recorded");
                }
            } catch {
                diagnostic("warn", "access_mail_audit_failed");
            }
        }
        return {access_email: requested ? "requested" : "failed"};
    }

    return async (request: Request, diagnostic: RequestDiagnostic = () => {}): Promise<Response> => {
        const origin = request.headers.get("origin") ?? "";
        // CLI/API clients may omit Origin. Browser origins are an explicit allowlist;
        // authentication uses bearer headers, never ambient cookies.
        const headers: Record<string, string> = {
            "Content-Type": "application/json",
            "Cache-Control": "no-store, private",
            "X-Content-Type-Options": "nosniff",
            "Referrer-Policy": "no-referrer",
            Vary: "Origin",
        };
        if (origin && deps.origins.includes(origin)) {
            Object.assign(headers, {
                "Access-Control-Allow-Origin": origin,
                "Access-Control-Allow-Headers":
                    "authorization,apikey,content-type,x-client-info",
                "Access-Control-Allow-Methods":
                    "GET, PATCH, PUT, POST, DELETE, OPTIONS",
            });
        }
        const response = (status: number, data: unknown) =>
            new Response(JSON.stringify(data), {status, headers});
        if (origin && !deps.origins.includes(origin)) {
            return response(403, {error: "origin_not_allowed"});
        }
        if (request.method === "OPTIONS") {
            return new Response(null, {status: 204, headers});
        }
        const url = new URL(request.url);
        const segments = url.pathname.split("/").filter(Boolean);
        const index = segments.indexOf("accounts");
        const path =
            "/" + (index >= 0 ? segments.slice(index + 1) : segments).join("/");
        if (path === "/openapi.json" && request.method === "GET") {
            try {
                if (await deps.canPublishOpenApi?.()) return response(200, deps.openapi);
                return response(404, {error: "not_found"});
            } catch {
                return response(503, {error: "service_unavailable"});
            }
        }
        const token = /^Bearer (\S+)$/.exec(
            request.headers.get("authorization") ?? "",
        )?.[1];
        if (!token) return response(401, {error: "authentication_required"});
        try {
            const companyInvitation = path === "/v1/academy/company-invitations";
            const academyRetry = /^\/v1\/academy\/invitations\/([^/]+)\/retry$/.exec(path);
            if (path === "/v1/academy/users" || companyInvitation || academyRetry) {
                if (request.method !== "POST") return response(405, {error: "method_not_allowed"});
                const companyActor = companyInvitation ? await deps.resolveAcademyActor?.(token) : null;
                if (companyInvitation ? !uuid(companyActor) : !(await deps.authenticateAcademy?.(token)))
                    return response(401, {error: "authentication_required"});
                const input = await body(request);
                if (!object(input)) return response(400, {error: "invalid_request"});
                let course: unknown;
                let account = input;
                if (academyRetry) {
                    if (!uuid(academyRetry[1]) || Object.keys(input).some((key) => key !== "email" && key !== "idempotency_key")) {
                        return response(400, {error: "invalid_request"});
                    }
                    // Only the database can supply invitation metadata for a retry.
                    account = {...input, mode: "invite", role: "lecturer", organisation_id: null};
                }
                if (companyInvitation) {
                    const {course_id, email, display_name, idempotency_key, ...extra} = input;
                    if (!uuid(course_id) || Object.keys(extra).length > 0)
                        return response(400, {error: "invalid_request"});
                    course = course_id;
                    account = {email, display_name, idempotency_key, mode: "invite", role: "participant", organisation_id: course_id};
                }
                const {mode, password, role, organisation_id, ...metadata} = account;
                const base = await normalizedInvitation<Invitation>(deps, "account", metadata, parseInvitation);
                if (!base || (!academyRetry && !base.display_name) ||
                    (role !== "lecturer" && role !== "participant" && role !== "management" && role !== "client") ||
                    (role === "participant" || role === "client" ? !uuid(organisation_id) : organisation_id !== null) ||
                    (mode !== "password" && mode !== "invite") ||
                    (mode === "password" ? !validAccountPassword(password) : password !== undefined))
                    return response(400, {error: "invalid_request"});
                if (!deps.privilegedRpc || !deps.removeCreatedAccount ||
                    (mode === "password" ? !deps.createAccount : !deps.invitationsEnabled))
                    return response(503, {error: mode === "invite" ? "invitations_disabled" : "creation_disabled"});
                let invitation: Invitation<ProvisionedRole> = {...base, role,
                    organisation_id: !companyInvitation && typeof organisation_id === "string" ? organisation_id : null};
                const requestFields = {
                    p_request_id: invitation.idempotency_key,
                    p_email: invitation.email,
                    p_display_name: invitation.display_name,
                };
                const reservation = academyRetry
                    ? await deps.rpc(token, "academy_reserve_invitation_delivery_retry", {
                        p_invitation_id: academyRetry[1], p_email: invitation.email, p_request_id: invitation.idempotency_key,
                    })
                    : companyInvitation
                    ? await deps.privilegedRpc("reserve_academy_company_invitation", {
                        ...requestFields, p_creator: companyActor, p_course_id: course,
                    }) : await deps.rpc(token, "reserve_academy_account", {
                    ...requestFields,
                    p_role: invitation.role,
                    p_organisation_id: invitation.organisation_id,
                    p_mode: mode,
                });
                const requested = () => response(202, {status: "requested"});
                const reservationError = reservation.error?.code;
                if (reservationError === "42501") return response(403, {error: "permission_required"});
                if (reservationError === "PT409") {
                    const error = reservation.error?.details === "academy_seat_limit"
                        ? "academy_seat_limit" : "creation_conflict";
                    return response(409, {error});
                }
                if (reservationError === "PT429") return companyInvitation ? requested() : response(429, {error: "creation_rate_limited"});
                if (reservationError === "22023") return response(400, {error: "invalid_request"});
                if (companyInvitation && object(reservation.data) && reservation.data.status === "requested") return requested();
                if (reservation.error || !object(reservation.data) || !uuid(reservation.data.creation_id))
                    return response(503, {error: "creation_unavailable"});

                const record = reservation.data;
                const creationId = record.creation_id;
                if (academyRetry) {
                    const recovered = await normalizedInvitation<Invitation>(deps, "account", {
                        email: record.email, display_name: record.display_name, idempotency_key: invitation.idempotency_key,
                    }, parseInvitation);
                    const storedRole = record.role;
                    if (!recovered?.display_name ||
                        (storedRole !== "lecturer" && storedRole !== "participant" && storedRole !== "management" && storedRole !== "client") ||
                        (storedRole === "participant" || storedRole === "client" ? !uuid(record.organisation_id) : record.organisation_id !== null)) {
                        return response(503, {error: "creation_unavailable"});
                    }
                    invitation = {...recovered, role: storedRole, organisation_id: record.organisation_id as string | null};
                }
                const receipt = (status: number, userId: string, mail = {}) =>
                    companyInvitation ? requested() : response(status, {status: "created", user_id: userId, ...mail});
                if (record.status === "created" && uuid(record.user_id)) return receipt(200, record.user_id);
                if (record.status === "in_progress") return companyInvitation ? requested() : response(202, {status: "in_progress"});
                if (record.status !== "reserved" && record.status !== "cleanup")
                    return companyInvitation ? requested() : response(409, {error: "creation_conflict"});

                const finish = (decision: "complete" | "cleanup" | "discard", id: string | null) =>
                    deps.privilegedRpc!("finish_academy_account", {
                        p_creation_id: creationId, p_user_id: id, p_decision: decision,
                    });
                let createdId: string | null = null;
                let completionCode: string | undefined;
                if (record.status === "reserved") {
                    try {
                        const identity = mode === "invite"
                            ? await deps.sendInvitation(invitation, `${deps.appOrigin}/auth/callback`)
                            : await deps.createAccount!({...invitation, password: password as string});
                        if (!uuid(identity)) throw new Error("creation_failed");
                        createdId = identity;
                        const completed = await finish("complete", identity);
                        completionCode = completed.error?.code;
                        if (!completed.error && object(completed.data) &&
                            completed.data.status === "created" && completed.data.user_id === identity)
                            return receipt(201, identity, mode === "password" ? await accessMail(diagnostic, invitation.email) : {});
                    } catch (error) {
                        if (mode === "invite" && !createdId && definiteInvitationRejection(error)) {
                            const rejected = await deps.privilegedRpc("academy_reject_invitation_delivery", {
                                p_creation_id: creationId,
                            });
                            if (!rejected.error && rejected.data === true) {
                                return companyInvitation ? requested() : response(502, {error: "creation_failed"});
                            }
                        }
                        // Auth or PostgREST may have committed before the transport failed.
                    }
                }
                const cleanup = await finish("cleanup", createdId);
                if (cleanup.error || !object(cleanup.data)) return companyInvitation ? requested() : response(502, {error: "creation_failed"});
                if (cleanup.data.status === "created" && uuid(cleanup.data.user_id))
                    return receipt(200, cleanup.data.user_id);
                if (cleanup.data.status === "cleanup" && uuid(cleanup.data.user_id)) {
                    const id = cleanup.data.user_id;
                    try {
                        await deps.removeCreatedAccount(id);
                        const discarded = await finish("discard", id);
                        if (discarded.error || !object(discarded.data) || discarded.data.status !== "failed")
                            return companyInvitation ? requested() : response(502, {error: "creation_failed"});
                    } catch (error) {
                        if (!companyInvitation) throw error;
                        return requested();
                    }
                }
                if (companyInvitation) return requested();
                return completionCode === "42501"
                    ? response(403, {error: "permission_required"})
                    : response(502, {error: "creation_failed"});
            }
            if (!(await deps.authenticate(token))) {
                return response(401, {error: "authentication_required"});
            }
            const call = async (name: string, args?: Record<string, unknown>) => {
                const result = await deps.rpc(token, name, args);
                if (result.error) {
                    if (name === "set_account_roles_checked" && result.error.code === "PT409") {
                        return response(409, {error: "account_access_conflict"});
                    }
                    const status =
                        result.error.code === "42501"
                            ? 403
                            : ["22023", "23514", "23505"].includes(result.error.code ?? "")
                                ? 400
                                : 503;
                    return response(status, {
                        error:
                            status === 403
                                ? "permission_required"
                                : status === 400
                                    ? "invalid_request"
                                    : "service_unavailable",
                    });
                }
                return response(200, result.data);
            };
            // Deletion plans are opaque database-owned capabilities. Target IDs and
            // kind names select a resource; they never establish authority or paths.
            if (path.startsWith("/v1/deletions/")) {
                const deletionCall = async (
                    name: string,
                    args?: Record<string, unknown>,
                ) => {
                    const result = await deps.rpc(token, name, args);
                    if (result.error) {
                        if (result.error.code === "42501") {
                            throw new Error("permission_required");
                        }
                        if (["23503", "40001", "P0001"].includes(result.error.code ?? "")) {
                            throw new Error("deletion_conflict");
                        }
                        if (["22023", "23514", "23505"].includes(result.error.code ?? "")) {
                            throw new Error("invalid_request");
                        }
                        throw new Error("deletion_unavailable");
                    }
                    return result.data;
                };
                const execute = async (operationId: string) => {
                    if (!deps.executeDeletion) throw new Error("deletion_unavailable");
                    const result = await deps.executeDeletion(token, operationId);
                    return response(result.status === "completed" ? 200 : 202, result);
                };
                if (path === "/v1/deletions/access") {
                    if (request.method !== "GET") {
                        return response(405, {error: "method_not_allowed"});
                    }
                    return response(200, await deletionCall("deletion_access"));
                }
                if (path === "/v1/deletions/operations") {
                    if (request.method !== "GET") {
                        return response(405, {error: "method_not_allowed"});
                    }
                    return response(200, await deletionCall("deletion_operations"));
                }
                if (path === "/v1/deletions/resources") {
                    if (request.method !== "GET") {
                        return response(405, {error: "method_not_allowed"});
                    }
                    const kind = url.searchParams.get("kind") ?? "";
                    const query = url.searchParams.get("q") ?? "";
                    const cursor = url.searchParams.get("cursor");
                    const limit = Number(url.searchParams.get("limit") ?? 25);
                    if (
                        !/^[a-z_]{1,40}$/.test(kind) ||
                        query.length > 120 ||
                        (cursor !== null && !uuid(cursor)) ||
                        !Number.isInteger(limit) ||
                        limit < 1 ||
                        limit > 100
                    ) {
                        return response(400, {error: "invalid_request"});
                    }
                    return response(
                        200,
                        await deletionCall("deletion_resources", {
                            p_kind: kind,
                            p_query: query,
                            p_cursor: cursor,
                            p_limit: limit,
                        }),
                    );
                }
                if (
                    path === "/v1/deletions/preview" ||
                    path === "/v1/deletions/confirm"
                ) {
                    if (request.method !== "POST" &&
                        !(request.method === "DELETE" && path === "/v1/deletions/confirm")) {
                        return response(405, {error: "method_not_allowed"});
                    }
                    const payload = await body(request);
                    if (!object(payload)) {
                        return response(400, {error: "invalid_request"});
                    }
                    if (path.endsWith("/preview")) {
                        if (
                            Object.keys(payload).some(
                                (key) => !["kind", "id"].includes(key),
                            ) ||
                            typeof payload.kind !== "string" ||
                            !/^[a-z_]{1,40}$/.test(payload.kind) ||
                            !uuid(payload.id)
                        ) {
                            return response(400, {error: "invalid_request"});
                        }
                        return response(
                            200,
                            await deletionCall("deletion_preview", {
                                p_kind: payload.kind,
                                p_id: payload.id,
                            }),
                        );
                    }
                    if (
                        Object.keys(payload).some(
                            (key) => !["plan_id", "request_id", "confirmation"].includes(key),
                        ) ||
                        !uuid(payload.plan_id) ||
                        !uuid(payload.request_id) ||
                        payload.confirmation !== "DELETE"
                    ) {
                        return response(400, {error: "invalid_request"});
                    }
                    const confirmed = await deletionCall("deletion_confirm", {
                        p_plan_id: payload.plan_id,
                        p_request_id: payload.request_id,
                        p_confirmation: payload.confirmation,
                    });
                    if (!object(confirmed) || !uuid(confirmed.operation_id)) {
                        throw new Error("deletion_unavailable");
                    }
                    // An idempotent retry can return a previously verified completion.
                    // Provider outages must never downgrade that committed result.
                    if (confirmed.status === "completed") return response(200, confirmed);
                    try {
                        return await execute(confirmed.operation_id);
                    } catch (error) {
                        // Confirmation has already committed the irreversible fence. Keep
                        // its receipt reachable when an external provider is unavailable;
                        // a 202 acknowledgement explicitly does not mean deletion success.
                        if (
                            error instanceof Error &&
                            error.message === "permission_required"
                        )
                            throw error;
                        return response(202, {...confirmed, status: "pending"});
                    }
                }
                const operation = /^\/v1\/deletions\/operations\/([^/]+)$/.exec(path);
                if (operation) {
                    if (request.method !== "POST") {
                        return response(405, {error: "method_not_allowed"});
                    }
                    const payload = await body(request);
                    if (
                        !uuid(operation[1]) ||
                        !object(payload) ||
                        Object.keys(payload).length > 0
                    ) {
                        return response(400, {error: "invalid_request"});
                    }
                    return await execute(operation[1]);
                }
                return response(404, {error: "not_found"});
            }
            // Own-profile and management requests use the same caller-scoped RPC path; target IDs never replace the actor.
            if (path === "/v1/me") {
                if (request.method === "GET") return await call("account_me");
                if (request.method === "PATCH") {
                    const payload = await body(request);
                    if (!object(payload)) {
                        return response(400, {error: "invalid_request"});
                    }
                    return await call("save_account_profile", {p_payload: payload});
                }
                return response(405, {error: "method_not_allowed"});
            }
            if (path === "/v1/roles" && request.method === "GET") {
                return await call("account_role_catalog");
            }
            if (path === "/v1/users" && request.method === "POST") {
                if (
                    !deps.createAccount ||
                    !deps.completeAccount ||
                    !deps.removeCreatedAccount
                )
                    return response(503, {error: "creation_disabled"});
                const payload = await body(request);
                if (!object(payload) || typeof payload.role !== "string" || !validAccountPassword(payload.password))
                    return response(400, {error: "invalid_request"});
                const {password, organisation_id, class_id, ...metadata} = payload;
                const participantCompany = payload.role === "participant" ? organisation_id : null;
                if (
                    (participantCompany != null && !uuid(participantCompany)) ||
                    (class_id != null && (!uuid(class_id) || !uuid(participantCompany)))
                ) return response(400, {error: "invalid_request"});
                const creation = await normalizedInvitation<Invitation>(deps, "account", {
                    ...metadata,
                    organisation_id: payload.role === "participant" ? null : organisation_id,
                }, parseInvitation);
                if (
                    !creation ||
                    !creation.display_name ||
                    (creation.role === "client" && !creation.organisation_id)
                )
                    return response(400, {error: "invalid_request"});
                const reservation = {
                    p_email: creation.email,
                    p_display_name: creation.display_name,
                    p_request_id: creation.idempotency_key,
                };
                const reserved = participantCompany
                    ? await deps.rpc(token, "reserve_participant_account_creation", {
                        ...reservation, p_organisation_id: participantCompany, p_class_id: class_id ?? null,
                    })
                    : await deps.rpc(token, "reserve_account_creation", {
                        ...reservation, p_role: creation.role, p_organisation_id: creation.organisation_id,
                    });
                if (reserved.error)
                    return response(
                        reserved.error.code === "42501"
                            ? 403
                            : reserved.error.code === "40001"
                                ? 409
                                : 400,
                        {
                            error:
                                reserved.error.code === "42501"
                                    ? "permission_required"
                                    : "invalid_request",
                        },
                    );
                const result = reserved.data as {
                    status: string;
                    creation_id?: string;
                    user_id?: string;
                };
                if (result.status !== "reserved")
                    return response(result.status === "created" ? 200 : 409, result);
                if (!uuid(result.creation_id))
                    return response(503, {error: "service_unavailable"});
                let createdId: string | null = null;
                try {
                    createdId = await deps.createAccount({...creation, password});
                    if (!uuid(createdId)) throw new Error("creation_failed");
                    await deps.completeAccount(result.creation_id, createdId, true);
                } catch {
                    // Only the freshly created identity can be rolled back. Existing email
                    // addresses are rejected by Auth and are never reused or reset.
                    if (createdId && uuid(createdId))
                        await deps.removeCreatedAccount(createdId);
                    await deps.completeAccount(result.creation_id, null, false);
                    return response(502, {error: "creation_failed"});
                }
                return response(201, {
                    status: "created",
                    creation_id: result.creation_id,
                    user_id: createdId,
                    ...await accessMail(diagnostic, creation.email, result.creation_id),
                });
            }
            if (path === "/v1/users" && request.method === "GET") {
                const limit = Number(url.searchParams.get("limit") ?? 50);
                const offset = Number(url.searchParams.get("offset") ?? 0);
                const search = url.searchParams.get("q") ?? "";
                if (
                    !Number.isInteger(limit) ||
                    limit < 1 ||
                    limit > 100 ||
                    !Number.isInteger(offset) ||
                    offset < 0 ||
                    offset > 100000 ||
                    search.length > 120
                ) {
                    return response(400, {error: "invalid_request"});
                }
                return await call("account_users", {
                    p_search: search,
                    p_limit: limit,
                    p_offset: offset,
                });
            }
            const organisationTarget =
                /^\/v1\/users\/([^/]+)\/organisations\/([^/]+)$/.exec(path);
            if (organisationTarget) {
                if (!uuid(organisationTarget[1]) || !uuid(organisationTarget[2])) {
                    return response(400, {error: "invalid_request"});
                }
                if (!["PUT", "DELETE"].includes(request.method)) {
                    return response(405, {error: "method_not_allowed"});
                }
                return await call("manage_client_organisation", {
                    p_user_id: organisationTarget[1],
                    p_organisation_id: organisationTarget[2],
                    p_remove: request.method === "DELETE",
                });
            }
            const target = /^\/v1\/users\/([^/]+)\/(roles|status)$/.exec(path);
            if (target) {
                if (!uuid(target[1])) {
                    return response(400, {error: "invalid_request"});
                }
                const expected = target[2] === "roles" ? "PUT" : "PATCH";
                if (request.method !== expected) {
                    return response(405, {error: "method_not_allowed"});
                }
                const payload = await body(request);
                if (!object(payload)) {
                    return response(400, {error: "invalid_request"});
                }
                if (target[2] === "roles") {
                    if (
                        Object.keys(payload).some(
                            (key) => !["roles", "expected_roles", "organisation_id", "participant_placement"].includes(key),
                        ) ||
                        (payload.organisation_id !== undefined &&
                            !uuid(payload.organisation_id)) ||
                        !Array.isArray(payload.roles) ||
                        payload.roles.length < 1 ||
                        payload.roles.length > 7 ||
                        payload.roles.some((role) => !roles.includes(role as AccountRole))
                    ) {
                        return response(400, {error: "invalid_request"});
                    }
                    const placement = payload.participant_placement;
                    if (
                        placement !== undefined && (
                            !payload.roles.includes("participant") ||
                            !object(placement) ||
                            Object.keys(placement).some((key) => !["organisation_id", "class_id"].includes(key)) ||
                            !uuid(placement.organisation_id) ||
                            (placement.class_id != null && !uuid(placement.class_id))
                        )
                    ) return response(400, {error: "invalid_request"});

                    const expectedRoles = payload.expected_roles;
                    if (expectedRoles !== undefined) {
                        if (!Array.isArray(expectedRoles) ||
                            expectedRoles.length > 7 ||
                            expectedRoles.some((role) => !roles.includes(role as AccountRole))
                        ) return response(400, {error: "invalid_request"});
                        return await call("set_account_roles_checked", {
                            p_user_id: target[1],
                            p_roles: payload.roles,
                            p_expected_roles: expectedRoles,
                            ...(payload.organisation_id === undefined
                                ? {}
                                : {p_organisation_id: payload.organisation_id}),
                            ...(placement === undefined
                                ? {}
                                : {
                                    p_participant_organisation_id: placement.organisation_id,
                                    p_participant_class_id: placement.class_id ?? null,
                                }),
                        });
                    }
                    if (placement !== undefined) {
                        return await call("set_roles_with_participant_company", {
                            p_user_id: target[1],
                            p_roles: payload.roles,
                            p_organisation_id: placement.organisation_id,
                            p_class_id: placement.class_id ?? null,
                            p_client_organisation_id: payload.organisation_id ?? null,
                        });
                    }
                    return await call(
                        payload.organisation_id === undefined
                            ? "set_account_roles"
                            : "set_account_roles_with_organisation",
                        {
                            p_user_id: target[1],
                            p_roles: payload.roles,
                            ...(payload.organisation_id === undefined
                                ? {}
                                : {p_organisation_id: payload.organisation_id}),
                        },
                    );
                }
                if (
                    Object.keys(payload).some((key) => key !== "active") ||
                    typeof payload.active !== "boolean"
                ) {
                    return response(400, {error: "invalid_request"});
                }
                return await call("set_user_active", {
                    p_user_id: target[1],
                    p_active: payload.active,
                });
            }
            if (
                path === "/v1/company-participant-invitations" &&
                request.method === "POST"
            ) {
                if (
                    !deps.invitationsEnabled ||
                    !deps.privilegedRpc ||
                    !deps.completeInvitation
                )
                    return response(503, {error: "invitations_disabled"});
                const invitation = await normalizedInvitation<Invitation<"participant"> & {class_id?: string}>(
                    deps, "participant", await body(request), parseCompanyParticipantInvitation,
                );
                if (!invitation) return response(400, {error: "invalid_request"});
                const reservation = await deps.rpc(
                    token,
                    invitation.class_id
                        ? "reserve_class_participant_invitation"
                        : "reserve_company_participant_invitation",
                    {
                        p_organisation_id: invitation.organisation_id,
                        p_email: invitation.email,
                        p_display_name: invitation.display_name,
                        p_request_id: invitation.idempotency_key,
                        ...(invitation.class_id ? {p_class_id: invitation.class_id} : {}),
                    },
                );
                if (reservation.error)
                    return response(
                        reservation.error.code === "42501"
                            ? 403
                            : reservation.error.code === "40001"
                                ? 409
                                : 400,
                        {
                            error:
                                reservation.error.code === "42501"
                                    ? "permission_required"
                                    : "invalid_request",
                        },
                    );
                const requestId = object(reservation.data) ? reservation.data.request_id : null;
                if (uuid(requestId)) {
                    try {
                        await deliverCompanyInvitation(deps, requestId, diagnostic);
                    } catch {
                        // The company response must not disclose account existence or delivery state.
                        diagnostic("warn", "company_invitation_dispatch_failed");
                    }
                }
                return response(202, {status: "requested"});
            }
            const retryInvitation = /^\/v1\/invitations\/([^/]+)\/retry$/.exec(path);
            if ((path === "/v1/invitations" || retryInvitation) && request.method === "POST") {
                if (!deps.invitationsEnabled) {
                    return response(503, {error: "invitations_disabled"});
                }
                const input = await body(request);
                let invitation = await normalizedInvitation<Invitation>(deps, "account", input, parseInvitation);
                if (!invitation ||
                    (retryInvitation && (!uuid(retryInvitation[1]) ||
                        !object(input) || Object.keys(input).some((key) => key !== "email" && key !== "idempotency_key")))) {
                    return response(400, {error: "invalid_request"});
                }
                // Complete the shared durable reservation before invoking external delivery.
                const reserved = retryInvitation
                    ? await deps.rpc(token, "reserve_invitation_delivery_retry", {
                        p_invitation_id: retryInvitation[1],
                        p_email: invitation.email,
                        p_request_id: invitation.idempotency_key,
                    })
                    : await deps.rpc(token, "reserve_account_invitation", {
                        p_email: invitation.email,
                        p_display_name: invitation.display_name,
                        p_role: invitation.role,
                        p_organisation_id: invitation.organisation_id,
                        p_idempotency_key: invitation.idempotency_key,
                    });
                if (reserved.error) {
                    return response(reserved.error.code === "42501" ? 403 : 400, {
                        error: reserved.error.code === "42501" ? "permission_required" : "invalid_request",
                    });
                }
                if (!object(reserved.data) || typeof reserved.data.status !== "string") {
                    return response(503, {error: "service_unavailable"});
                }
                const {status, invitation_id: invitationId} = reserved.data;
                // Retries and throttling return existing state without sending another invitation.
                if (status !== "reserved") {
                    return response(
                        status === "throttled" ? 429 : status === "idempotency_conflict" ? 409 : 200,
                        {status, invitation_id: invitationId},
                    );
                }
                if (retryInvitation && uuid(invitationId) && uuid(reserved.data.dispatch_id)) {
                    const outcome = await deliverCompanyInvitation(deps, reserved.data.dispatch_id, diagnostic);
                    return response(outcome === "failed" ? 502 : 200, {
                        status: outcome, invitation_id: invitationId,
                    });
                }
                if (retryInvitation) {
                    invitation = await normalizedInvitation<Invitation>(deps, "account", {
                        email: reserved.data.email,
                        display_name: reserved.data.display_name,
                        role: reserved.data.role,
                        organisation_id: reserved.data.organisation_id,
                        idempotency_key: invitation.idempotency_key,
                    }, parseInvitation);
                }
                if (!uuid(invitationId) || !invitation) {
                    return response(503, {error: "service_unavailable"});
                }
                let userId: string;
                try {
                    userId = await deps.sendInvitation(
                        invitation,
                        new URL("/auth/callback", deps.appOrigin).toString(),
                    );
                } catch (error) {
                    if (deps.rejectInvitationDelivery) {
                        await deps.rejectInvitationDelivery(invitationId, definiteInvitationRejection(error));
                    } else {
                        await deps.completeInvitation(invitationId, null, invitation.display_name, false);
                    }
                    return response(502, {status: "failed", invitation_id: invitationId});
                }
                // An error finalizing an accepted invite must never release its reservation.
                await deps.completeInvitation(invitationId, userId, invitation.display_name, true);
                return response(200, {status: "sent", invitation_id: invitationId});
            }
            return response(404, {error: "not_found"});
        } catch (error) {
            const code = error instanceof Error ? error.message : "";
            return response(
                code === "permission_required"
                    ? 403
                    : code === "deletion_conflict"
                        ? 409
                        : code === "request_too_large"
                            ? 413
                            : code === "json_required"
                                ? 415
                                : code === "invalid_request" || error instanceof SyntaxError
                                    ? 400
                                    : 503,
                {
                    error: [
                        "request_too_large",
                        "json_required",
                        "invalid_request",
                        "permission_required",
                        "deletion_conflict",
                        "deletion_unavailable",
                    ].includes(code)
                        ? code
                        : error instanceof SyntaxError
                            ? "invalid_request"
                            : "service_unavailable",
                },
            );
        }
    };
}
