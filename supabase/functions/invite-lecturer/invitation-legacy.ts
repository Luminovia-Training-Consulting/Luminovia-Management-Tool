import type {SupabaseClient} from 'npm:@supabase/supabase-js@2.119.0';
import {nativeUser} from "../_shared/native.ts";
import {nativeInvitations, normalizeInvitation} from "../_shared/invitation-input.ts";
import type {InviteBody, InviteDependencies, InvitationPlan} from "./handler.ts";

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

export async function prepareLegacy(
    deps: InviteDependencies,
    token: string,
    parsed: unknown,
): Promise<InvitationPlan> {
    const input = deps.normalizeInvitation ? await deps.normalizeInvitation(parsed) : parseBody(parsed);
    if (!input) return {http: 400, body: {error: "invalid_request"}};
    if (!deps.reserve) throw new Error("Missing reservation adapter");
    const body = await deps.reserve(token, input);
    const http = body.status === "throttled" ? 429 : body.status === "idempotency_conflict" ? 409 : 200;
    return {http, body, delivery: body.status === "reserved" ? input : undefined};
}

export function legacyReservation(client: (token: string) => SupabaseClient):
    Pick<InviteDependencies, "reserve" | "normalizeInvitation"> {
    return {
        normalizeInvitation: nativeInvitations
            ? (input) => normalizeInvitation<InviteBody>("lecturer", input)
            : undefined,
        reserve: async (token, body) => {
            const args = {p_email: body.email, p_idempotency_key: body.idempotency_key};
            // The legacy two-argument wrapper fixes the role and defers the name to completion.
            const {data, error} = await nativeUser(token, 'reserve_account_invitation', {
                ...args, p_role: 'lecturer', p_display_name: '', p_organisation_id: null,
            }, () => client(token).rpc('reserve_invitation', args));
            if (error) throw error;
            return data;
        },
    };
}
