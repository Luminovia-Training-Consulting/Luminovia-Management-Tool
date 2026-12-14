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
