import type {InviteBody} from "./handler.ts";

// Reject unknown fields and normalize email, display name and retry key.
export function parseBody(value: unknown): InviteBody | null {
    if (!value || typeof value !== "object" || Array.isArray(value)) return null;
    const v = value as Record<string, unknown>;
    if (
        Object.keys(v).some(
            (k) => !["email", "display_name", "idempotency_key"].includes(k),
        )
    )
        return null;
    if (typeof v.email !== "string" || typeof v.idempotency_key !== "string")
        return null;
    const email = v.email.trim().toLowerCase();
    if (
        email.length > 254 ||
        !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email) ||
        !/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(
            v.idempotency_key,
        )
    )
        return null;
    if (
        v.display_name !== undefined &&
        (typeof v.display_name !== "string" || v.display_name.length > 120)
    )
        return null;
    return {
        email,
        idempotency_key: v.idempotency_key,
        display_name:
            typeof v.display_name === "string" ? v.display_name.trim() : "",
    };
}
