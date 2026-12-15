import {nativeEnabled, workerRequest} from "./native.ts";

export const nativeInvitations = nativeEnabled("PORTAL_RUST_IDENTITY_WORKER");

// Pass only scalar invitation fields to the private worker. Auth credentials
// and arbitrary nested payloads never belong in the normalization request.
const fields = new Set(["email", "display_name", "role", "organisation_id", "class_id", "idempotency_key"]);
function safeMetadata(input: unknown) {
    return !!input && typeof input === "object" && !Array.isArray(input) &&
        Object.entries(input).every(([key, value]) => fields.has(key) &&
            (value == null || typeof value === "string"));
}

export async function normalizeInvitation<T>(
    kind: "lecturer" | "account" | "participant" | "academy" | "academy_company" | "academy_retry",
    input: unknown,
): Promise<T | null> {
    if (kind.startsWith("academy")) {
        if (!input || typeof input !== "object" || Array.isArray(input) ||
            !Object.entries(input).every(([key, value]) =>
                (fields.has(key) || key === "course_id" || key === "mode") &&
                (value === null || typeof value === "string"))) return null;
    } else if (!safeMetadata(input)) return null;
    const result = await workerRequest<T>("identity", "normalize_invitation", JSON.stringify({kind, input}));
    if (result.error) throw new Error("invitation_unavailable");
    return result.data;
}

/** Validate account metadata and never send the locally validated password over IPC. */
export async function accountCreationInput<T = unknown>(input: unknown): Promise<T | null> {
    if (!safeMetadata(input)) return null;
    const result = await workerRequest<T>("identity", "account_creation_input", JSON.stringify({input}));
    if (result.error) throw new Error("creation_unavailable");
    return result.data;
}

export const nativeInvitationRejection = nativeInvitations
    ? async (error: unknown) => {
        if (!error || typeof error !== "object") return false;
        const status = "status" in error ? error.status : null;
        const code = "code" in error ? error.code : null;
        if (![400, 422, 429].includes(status as number) ||
            !["over_email_send_rate_limit", "email_address_invalid", "email_address_not_authorized"].includes(code as string)) return false;
        try {
            const result = await workerRequest<boolean>("identity", "invitation_rejection", JSON.stringify({status, code}));
            return !result.error && result.data === true;
        } catch {
            return false;
        }
    }
    : undefined;
