import {nativeEnabled, workerRequest} from "./native.ts";

export const nativeInvitations = nativeEnabled("PORTAL_RUST_IDENTITY_WORKER");

// Pass only scalar invitation fields to the private worker. Auth credentials
// and arbitrary nested payloads never belong in the normalization request.
const fields = new Set(["email", "display_name", "role", "organisation_id", "class_id", "idempotency_key"]);
export async function normalizeInvitation<T>(
    kind: "lecturer" | "account" | "participant",
    input: unknown,
): Promise<T | null> {
    if (!input || typeof input !== "object" || Array.isArray(input) ||
        Object.entries(input).some(([key, value]) => !fields.has(key) ||
            (value !== null && value !== undefined && typeof value !== "string"))) return null;
    const result = await workerRequest<T>("identity", "normalize_invitation", JSON.stringify({kind, input}));
    if (result.error) throw new Error("invitation_unavailable");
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
