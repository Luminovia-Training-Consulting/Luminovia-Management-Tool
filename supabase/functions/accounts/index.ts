/**
 * Deno account API connecting the handler to native Auth, caller-scoped RPCs,
 * reserved invitations and database-confirmed permanent deletion operations.
 */
import {nativeService, nativeUser, nativePublic, nativeWorkerEnabled, nativePortalActor, workerRequest, storageOnly} from "../_shared/native.ts";
import {nativeInvitations, normalizeInvitation, nativeInvitationRejection, accountCreationInput} from "../_shared/invitation-input.ts";
import {withRequestLogging} from "../_shared/request-logging.ts";
import {authAdmin} from "../_shared/auth-admin.ts";
import {userVerifier} from "../_shared/auth-user.ts";
import {type AccountCreation, type AcademyPlan, createAccountHandler} from "./handler.ts";
import { invitationsAvailable } from "../_shared/invitation-availability.ts";
import {accountOpenApi} from "./openapi.ts";
import type {DeletionResult} from "./deletion-result.ts";

const url = Deno.env.get("SUPABASE_URL") ?? "";
const publicKey = Deno.env.get("SUPABASE_ANON_KEY") ?? "";
const serviceKey = Deno.env.get("SUPABASE_SERVICE_ROLE_KEY") ?? "";
const admin = authAdmin(url, serviceKey);
const verifyUser = userVerifier(url, publicKey);
const mixed = storageOnly ? undefined : await import("../_shared/rpc-client-legacy.ts");
const client = mixed?.serviceClient(name => Deno.env.get(name));
function legacyService() {
    if (!client) throw new Error("native service required");
    return client;
}
function caller(token: string) {
    if (!mixed) throw new Error("native user required");
    return mixed.callerClient(url, publicKey, token);
}

// Academy operators have a separate account scope. Auth establishes the
// session and the Rust reservation checks its specific Academy permissions.
async function academySession(token: string) {
    const {data, error} = await verifyUser(token);
    return !error && Boolean(data.user);
}
const origins = (Deno.env.get("PORTAL_ALLOWED_ORIGINS") ?? "")
    .split(",")
    .map((value) => value.trim())
    .filter(Boolean);
const appOrigin = Deno.env.get("PORTAL_APP_ORIGIN") ?? "";

/** Never leak provider errors, tokens, paths or private SQL details over HTTP. */
function deletionError(error: { code?: string } | null): void {
    if (error) {
        throw new Error(
            error.code === "42501"
                ? "permission_required"
                : ["23503", "40001", "P0001"].includes(error.code ?? "")
                    ? "deletion_conflict"
                    : "deletion_unavailable",
        );
    }
}

// Pin the issuer for this isolate. An invalid flag or a later configuration
// change must never turn a native attempt into a second, legacy operation.
const removalMode = Deno.env.get("PORTAL_RUST_REMOVAL_WORKER") ?? "0";
// An isolated account switch is invalid. Fence the whole removal path
// until the operator restores a consistent issuer across both processes.
const accountMode = Deno.env.get("PORTAL_RUST_REMOVAL_ACCOUNT") ?? "0";
const useRemoval = storageOnly || removalMode !== "0" || accountMode !== "0";
const unavailableRemoval = {data: null, error: {code: "08006"}};
const removalId = (value: unknown): value is string =>
    typeof value === "string" &&
    /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(value);


function receipt(data: unknown, operationId?: string): DeletionResult {
    const value = data as Partial<DeletionResult> | null;
    if (!value || typeof value !== "object" || Object.keys(value).length !== 4 ||
        !removalId(value.operation_id) || !removalId(value.id) ||
        (operationId !== undefined && value.operation_id !== operationId.toLowerCase()) ||
        typeof value.kind !== "string" || !/^[a-z_]{1,40}$/.test(value.kind) ||
        (value.kind === "account" && accountMode !== "1") ||
        (value.status !== "pending" && value.status !== "failed" && value.status !== "completed")) {
        throw new Error("deletion_unavailable");
    }
    return {operation_id: value.operation_id, id: value.id, kind: value.kind, status: value.status};
}

async function removal(
    token: string,
    name: "deletion_preview" | "deletion_confirm" | "deletion_execution",
    args: Record<string, unknown>,
) {
    if (removalMode !== "1" || (accountMode !== "0" && accountMode !== "1") ||
        (storageOnly && accountMode !== "1") ||
        !/^[\w-]+\.[\w-]+\.[\w-]+$/.test(token) ||
        token === publicKey || token === Deno.env.get("SUPABASE_SERVICE_ROLE_KEY")) {
        return unavailableRemoval;
    }
    // Confirmation accepts an opaque plan ID. The worker must check the
    // stored target under lock before fencing any unsupported operation.
    if (name === "deletion_preview" && args.p_kind === "account" && accountMode !== "1") {
        return {data: null, error: {code: "42501"}};
    }
    // Bind even opaque confirmation and execution requests to the current
    // mode. This field is outside the user arguments and covered by IPC HMAC.
    const envelope = accountMode === "1" ? {token, args, accounts: true} : {token, args};
    return await nativeService<unknown>(
        "removal", name, envelope, () => Promise.resolve(unavailableRemoval),
    );
}

async function reviewRemoval(
    token: string,
    name: string,
    args?: Record<string, unknown>,
) {
    if (!args || (name !== "deletion_preview" && name !== "deletion_confirm")) return unavailableRemoval;
    const result = await removal(token, name, args);
    if (result.error) return {data: null, error: {code: result.error.code}};
    if (name === "deletion_confirm") return {data: receipt(result.data), error: null};
    const plan = result.data as Record<string, unknown> | null;
    if (!plan || !removalId(plan.plan_id) || !removalId(args.p_id) ||
        plan.id !== args.p_id.toLowerCase() || plan.kind !== args.p_kind ||
        typeof plan.label !== "string" || typeof plan.expires_at !== "string" ||
        !plan.counts || typeof plan.counts !== "object" || Array.isArray(plan.counts) ||
        !Array.isArray(plan.blockers) || plan.can_confirm !== (plan.blockers.length === 0) ||
        Object.keys(plan).some((key) => ![
            "plan_id", "id", "kind", "label", "counts", "blockers", "can_confirm", "expires_at",
            "contact_reassignment", "course_reference_links",
        ].includes(key))) return unavailableRemoval;
    return {data: plan, error: null};
}

Deno.serve(withRequestLogging("accounts",
    createAccountHandler({
        origins,
        appOrigin,
        openapi: accountOpenApi,
        canPublishOpenApi: async () => {
            // The static internal facade description is itself edition scoped.
            // Consult the trusted bootstrap read rather than a build variable.
            const result = await nativePublic("installation_capabilities", {}, () => legacyService().rpc("installation_capabilities")
                .abortSignal(AbortSignal.timeout(3000)));
            if (result.error || typeof result.data?.edition !== "string") {
                throw new Error("installation_unavailable");
            }
            return result.data.edition === "internal";
        },
        invitationsEnabled: invitationsAvailable(
            Deno.env.get("PORTAL_INVITES_ENABLED"), appOrigin, origins,
        ),
        roleCommand: nativeWorkerEnabled("identity")
            ? async (target: string, input: Record<string, unknown>) => {
                const result = await workerRequest<{name: string; args: Record<string, unknown>}>(
                    "identity", "role_command", JSON.stringify({target, input}),
                );
                if (result.error) throw new Error("service_unavailable");
                return result.data;
            }
            : undefined,
        normalizeInvitation: nativeInvitations ? normalizeInvitation : undefined,
        academyInput: nativeInvitations ? (kind, input) => normalizeInvitation<AcademyPlan>(kind, input) : undefined,
        accountCreationInput: nativeInvitations ? accountCreationInput<AccountCreation> : undefined,
        invitationRejected: nativeInvitationRejection,
        authenticateAcademy: academySession,
        resolveAcademyActor: async (token) => {
            if (storageOnly) return nativePortalActor(token);
            const client = caller(token);
            const user = await client.auth.getUser(token);
            if (user.error || !user.data.user) return null;
            // The subsequent company invitation uses a service RPC, so verify
            // the actual caller session through the current portal access gate.
            const access = await nativeUser(token, "portal_access", {}, () => client.rpc("portal_access"));
            return !access.error && access.data === true ? user.data.user.id : null;
        },
        authenticate: async (token) => {
            if (!storageOnly) {
                const user = await verifyUser(token);
                if (user.error || !user.data.user) return false;
            }
            const active = await nativeUser(token, "account_me", {}, () => caller(token).rpc("account_me"));
            return !active.error;
        },
        rpc: async (token, name, args) => {
            const legacy = () => caller(token).rpc(name, args);
            // Snapshot, confirmation and execution must use the same permit issuer.
            if (name.startsWith("deletion_") && !["deletion_access","deletion_resources","deletion_operations"].includes(name)) {
                if (useRemoval) return await reviewRemoval(token, name, args);
                const {data, error} = await legacy();
                return {data, error};
            }
            return nativeUser(token, name, args ?? {}, legacy);
        },
        privilegedRpc: async (name, args) => {
            const family = name === "_record_account_access_mail" ? "entry" : "identity";
            return nativeService(family, name, args ?? {}, () => legacyService().rpc(name, args));
        },
        executeDeletion: async (token, operationId) => {
            if (useRemoval) {
                const result = await removal(token, "deletion_execution", {p_operation_id: operationId});
                deletionError(result.error);
                return receipt(result.data, operationId);
            }
            const {executeLegacyDeletion} = await import("./deletion-legacy.ts");
            return executeLegacyDeletion(token, operationId, caller, legacyService(), deletionError);
        },
        createAccount: async (account) => {
            const result = await admin.createUser({
                email: account.email,
                password: account.password,
                email_confirm: true,
                app_metadata: {portal_temporary_password: true},
            });
            if (result.error || !result.data.user) throw new Error("creation_failed");
            return result.data.user.id;
        },
        sendAccountAccess: async (email) => {
            if (!origins.includes(appOrigin)) throw new Error("mail_origin_unavailable");
            const endpoint = new URL(`${url.replace(/\/$/, "")}/auth/v1/recover`);
            endpoint.searchParams.set("redirect_to", `${appOrigin}/auth/callback?setup=1`);
            const result = await fetch(endpoint, {
                method: "POST",
                redirect: "error",
                signal: AbortSignal.timeout(8_000),
                headers: {
                    "Content-Type": "application/json",
                    apikey: publicKey,
                    Authorization: `Bearer ${publicKey}`,
                },
                body: JSON.stringify({email}),
            });
            try {
                if (!result.ok) throw new Error("access_mail_unavailable");
            } finally {
                await result.body?.cancel().catch(() => undefined);
            }
        },
        completeAccount: async (id, userId, success) => {
            const args = {
                p_creation_id: id,
                p_user_id: userId,
                p_success: success,
            };
            const result = await nativeService("identity", "complete_account_creation", args,
                () => legacyService().rpc("complete_account_creation", args));
            if (result.error) throw new Error("creation_failed");
        },
        removeCreatedAccount: async (id) => {
            const result = await admin.deleteUser(id);
            if (result.error) throw new Error("creation_cleanup_failed");
        },
        sendInvitation: async (invitation, redirectTo) => {
            const result = await admin.inviteUserByEmail(
                invitation.email,
                {redirectTo},
            );
            if (result.error || !result.data.user) {
                throw result.error ?? new Error("invitation_unavailable");
            }
            return result.data.user.id;
        },
        rejectInvitationDelivery: async (id, definite) => {
            const args = {
                p_invitation_id: id,
                p_definite_rejection: definite,
            };
            const result = await nativeService("identity", "complete_invitation_delivery_failure", args,
                () => legacyService().rpc("complete_invitation_delivery_failure", args));
            if (result.error) throw new Error("invitation_unavailable");
        },
        completeInvitation: async (id, userId, displayName, success) => {
            const args = {
                p_invitation_id: id,
                p_user_id: userId,
                p_display_name: displayName,
                p_success: success,
            };
            const result = await nativeService("identity", "complete_account_invitation", args,
                () => legacyService().rpc("complete_account_invitation", args));
            if (result.error) throw new Error("invitation_unavailable");
        },
    }),
));
