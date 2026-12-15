/**
 * Testable invitation handler with durable database reservation before delivery. Do not automatically resend ambiguous results; the reservation distinguishes retries.
 */
/** Dependency-injected invitation boundary. All sends require a durable DB reservation first. */
import {boundedJson, RequestBodyTooLarge} from "../_shared/bounded-body.ts";
import {invitationRejected} from "../_shared/invitation-delivery-rejection.ts";

// Validated request with normalized email and an explicit retry key.
export type InviteBody = {
    email: string;
    display_name: string;
    idempotency_key: string;
};
// Durable reservation result; only reserved permits delivery.
type Reservation = { status: string; invitation_id?: string };
export type InvitationPlan = {
    http: number;
    body: Reservation | {error: string};
    delivery?: InviteBody;
};
// Testable boundary for actual caller permissions, reservation, delivery and durable completion.
export type InviteDependencies = {
    enabled: boolean;
    prepare?: (token: string, input: unknown) => Promise<InvitationPlan>;
    normalizeInvitation?: (input: unknown) => Promise<InviteBody | null>;
    invitationRejected?: (error: unknown) => Promise<boolean>;
    allowedOrigins: readonly string[];
    appOrigin: string;
    authorize: (token: string) => Promise<boolean>;
    reserve?: (token: string, body: InviteBody) => Promise<Reservation>;
    send: (body: InviteBody, redirectTo: string) => Promise<string>;
    rejectDelivery?: (id: string, definite: boolean) => Promise<void>;
    complete: (
        id: string,
        userId: string | null,
        name: string,
        success: boolean,
    ) => Promise<void>;
};

// Check origin/Auth and reserve durably before sending; ambiguous delivery failures remain blocked against automatic retries.
export function createHandler(deps: InviteDependencies) {
    return async (request: Request): Promise<Response> => {
        const origin = request.headers.get("Origin") ?? "";
        const allowed = deps.allowedOrigins.includes(origin);
        const headers: Record<string, string> = {
            "Content-Type": "application/json",
            "Cache-Control": "no-store",
            Vary: "Origin",
        };
        if (allowed)
            Object.assign(headers, {
                "Access-Control-Allow-Origin": origin,
                "Access-Control-Allow-Headers":
                    "authorization,apikey,content-type,x-client-info",
                "Access-Control-Allow-Methods": "POST, OPTIONS",
            });
        const respond = (status: number, body: unknown) =>
            new Response(JSON.stringify(body), {status, headers});
        if (!allowed) return respond(403, {error: "origin_not_allowed"});
        if (request.method === "OPTIONS")
            return new Response(null, {status: 204, headers});
        if (request.method !== "POST")
            return respond(405, {error: "method_not_allowed"});
        if (!deps.enabled) return respond(503, {error: "invitations_disabled"});
        const token = /^Bearer (\S+)$/.exec(
            request.headers.get("Authorization") ?? "",
        )?.[1];
        if (!token) return respond(401, {error: "authentication_required"});
        try {
            if (!(await deps.authorize(token)))
                return respond(403, {error: "permission_required"});
            let parsed: unknown;
            try {
                parsed = await boundedJson(request, 2048);
            } catch (error) {
                if (error instanceof RequestBodyTooLarge)
                    return respond(413, {error: "request_too_large"});
                return respond(400, {error: "invalid_request"});
            }
            const plan = deps.prepare
                ? await deps.prepare(token, parsed)
                : await (await import("./invitation-legacy.ts")).prepareLegacy(deps, token, parsed);
            const reservation = plan.body;
            if (!("status" in reservation) || reservation.status !== "reserved") {
                return respond(plan.http, reservation);
            }
            if (plan.http !== 200 || !reservation.invitation_id || !plan.delivery) {
                throw new Error("Reservation unavailable");
            }
            const body = plan.delivery;
            let userId: string;
            try {
                userId = await deps.send(
                    body,
                    new URL("/auth/callback", deps.appOrigin).toString(),
                );
            } catch (error) {
                if (deps.rejectDelivery) {
                    await deps.rejectDelivery(reservation.invitation_id, await invitationRejected(error, deps.invitationRejected));
                } else {
                    await deps.complete(reservation.invitation_id, null, body.display_name, false);
                }
                return respond(502, {
                    status: "failed",
                    invitation_id: reservation.invitation_id,
                });
            }
            // Failure after the email sent leaves reservation in_progress, preventing duplicate send.
            await deps.complete(
                reservation.invitation_id,
                userId,
                body.display_name,
                true,
            );
            return respond(200, {
                status: "sent",
                invitation_id: reservation.invitation_id,
            });
        } catch {
            return respond(503, {error: "invitation_unavailable"});
        }
    };
}
