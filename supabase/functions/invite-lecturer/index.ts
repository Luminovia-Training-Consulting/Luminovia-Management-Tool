/**
 * Deno lecturer-invitation entry point. Authorization/reservation use the actual user JWT; only delivery/completion use server-side Auth administration privileges.
 */
import {nativeService, nativeUser, storageOnly} from "../_shared/native.ts";
import {nativeInvitationRejection} from "../_shared/invitation-input.ts";
import {withRequestLogging} from "../_shared/request-logging.ts";
import {createClient} from 'npm:@supabase/supabase-js@2.119.0';
import {createHandler, type InvitationPlan} from './handler.ts';

const url = Deno.env.get('SUPABASE_URL') ?? '';
const anon = Deno.env.get('SUPABASE_ANON_KEY') ?? '';
const secret = Deno.env.get('SUPABASE_SERVICE_ROLE_KEY') ?? '';
// Bind authorization/reservation to the caller's real JWT rather than the service client.
const client = (token: string) => createClient(url, anon, {global: {headers: {Authorization: `Bearer ${token}`}}, auth: {persistSession: false, autoRefreshToken: false}});
const service = createClient(url, secret, {auth: {persistSession: false, autoRefreshToken: false}});
const appOrigin = Deno.env.get('PORTAL_APP_ORIGIN') ?? '';
const origins = (Deno.env.get('PORTAL_ALLOWED_ORIGINS') ?? '').split(',').map(x => x.trim()).filter(Boolean);
const enabled = Deno.env.get('PORTAL_INVITES_ENABLED') === 'true' && origins.includes(appOrigin);

const legacyReservation = storageOnly ? {} :
    (await import("./invitation-legacy.ts")).legacyReservation(client);
Deno.serve(withRequestLogging("invite-lecturer", createHandler({
    enabled, allowedOrigins: origins, appOrigin,
    invitationRejected: nativeInvitationRejection,
    prepare: storageOnly ? async (token, input) => {
        if (!input || typeof input !== "object" || Array.isArray(input) ||
            !Object.entries(input).every(([key, value]) =>
                ["email", "display_name", "idempotency_key"].includes(key) && typeof value === "string")) {
            return {http: 400, body: {error: "invalid_request"}};
        }
        const {data, error} = await nativeUser<InvitationPlan>(token, "reserve_invitation", {p_invitation: input}, () => {
            throw new Error("native invitation required");
        });
        if (error || !data || ![200, 400, 409, 429].includes(data.http) || !data.body) {
            throw new Error("invitation_unavailable");
        }
        return data;
    } : undefined,
    ...legacyReservation,
    authorize: async (token) => {
        const user = client(token);
        // In storage-only mode Rust authenticates this bearer before resolving permissions.
        if (!storageOnly) {
            const {data, error} = await user.auth.getUser(token);
            if (error || !data.user) return false;
        }
        const permissions = await nativeUser(token, 'get_my_permissions', {}, () => user.rpc('get_my_permissions'));
        return !permissions.error && Array.isArray(permissions.data) && permissions.data.includes('users.manage');
    },
    send: async (body, redirectTo) => {
        const {data, error} = await service.auth.admin.inviteUserByEmail(body.email, {redirectTo});
        if (error || !data.user) throw error ?? new Error('Invitation failed');
        return data.user.id;
    },
    rejectDelivery: async (id, definite) => {
        const args = {
            p_invitation_id: id,
            p_definite_rejection: definite,
        };
        const {error} = await nativeService("identity", "complete_invitation_delivery_failure", args,
            () => service.rpc("complete_invitation_delivery_failure", args));
        if (error) throw error;
    },
    complete: async (id, userId, name, success) => {
        const args = {p_invitation_id: id, p_user_id: userId, p_display_name: name, p_success: success};
        const {error} = await nativeService("identity", "complete_invitation", args,
            () => service.rpc("complete_invitation", args));
        if (error) throw error;
    },
})));
