/** Bounded integration-only HTTP intake: validate/authenticate before one durable RPC. */
import {timingSafeEqual} from "node:crypto";
import {boundedJson, RequestBodyTooLarge} from "../_shared/bounded-body.ts";

export interface EnquiryConfiguration {
    enabled: boolean;
    integrationToken: string;
    websiteOrigin: string;
    privacyNoticeVersion: string;
}

export interface EnquiryDependencies {
    receiveForm?: (sender: string, privacyVersion: string, form: unknown) => Promise<{ data: unknown; error: { code?: string; message?: string } | null }>;
    receive: (
        sender: string,
        submission: string,
        payload: Record<string, unknown>,
    ) => Promise<{
        data: unknown;
        error: { code?: string; message?: string } | null;
    }>;
}

const uuid =
    /^[0-9a-f]{8}-[0-9a-f]{4}-[1-8][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;
const encoder = new TextEncoder();

/** Fixed-size digest comparisons avoid revealing useful token-prefix timing. */
async function digest(text: string) {
    return new Uint8Array(
        await crypto.subtle.digest("SHA-256", encoder.encode(text)),
    );
}

/** Accept exact server-owned origins only; permissive paths/wildcards are configuration errors. */
function validOrigin(value: string) {
    try {
        const url = new URL(value);
        return (
            url.origin === value &&
            (url.protocol === "https:" ||
                (url.protocol === "http:" &&
                    ["127.0.0.1", "localhost", "[::1]"].includes(url.hostname)))
        );
    } catch {
        return false;
    }
}

/** Normalise a small allowlist; no claimed identity/role/customer identifier is accepted. */

/** Authenticated server-to-server intake; never embed its token in the Website. */
export function createWebsiteEnquiryHandler(
    configuration: EnquiryConfiguration,
    dependencies: EnquiryDependencies,
) {
    return async (request: Request): Promise<Response> => {
        const headers = {
            "Content-Type": "application/json",
            "Cache-Control": "no-store, private",
            Pragma: "no-cache",
            "X-Content-Type-Options": "nosniff",
            "Referrer-Policy": "no-referrer",
        };
        const json = (status: number, body: unknown) =>
            new Response(JSON.stringify(body), {status, headers});
        if (request.method !== "POST")
            return json(405, {error: "method_not_allowed"});
        if (
            !configuration.enabled ||
            configuration.integrationToken.length < 32 ||
            configuration.integrationToken.length > 256 ||
            !validOrigin(configuration.websiteOrigin) ||
            configuration.privacyNoticeVersion.length < 1 ||
            configuration.privacyNoticeVersion.length > 120
        )
            return json(503, {error: "integration_unavailable"});
        // Origin is only a secondary boundary. Authentication always uses the
        // separately provisioned server credential; client IP headers are ignored.
        const origin = request.headers.get("Origin");
        if (origin !== null && origin !== configuration.websiteOrigin)
            return json(403, {error: "origin_not_allowed"});
        const token = request.headers.get("X-Luminovia-Integration-Token") ?? "";
        if (
            token.length < 32 ||
            token.length > 256 ||
            !timingSafeEqual(
                await digest(token),
                await digest(configuration.integrationToken),
            )
        )
            return json(401, {error: "integration_authentication_required"});
        if (
            request.headers
                .get("Content-Type")
                ?.split(";")[0]
                .trim()
                .toLowerCase() !== "application/json"
        )
            return json(415, {error: "json_required"});
        let raw: unknown;
        try {
            raw = await boundedJson(request, 24000);
        } catch (error) {
            return json(
                error instanceof RequestBodyTooLarge ? 413 : 400,
                {error: "invalid_request"},
            );
        }
        const sender = [...(await digest(configuration.integrationToken))]
            .map((byte) => byte.toString(16).padStart(2, "0"))
            .join("");
        try {
            let receipt: string;
            let result;
            if (dependencies.receiveForm) {
                const id = (raw as Record<string, unknown> | null)?.submission_id;
                if (typeof id !== "string" || !uuid.test(id)) return json(400, {error: "invalid_request"});
                receipt = id;
                result = await dependencies.receiveForm(sender, configuration.privacyNoticeVersion, raw);
            } else {
                const {validatedInput} = await import("./legacy.ts");
                const input = validatedInput(uuid, raw);
                if (!input || input.payload.privacy_notice_version !== configuration.privacyNoticeVersion) return json(400, {error: "invalid_request"});
                receipt = input.submission;
                result = await dependencies.receive(sender, input.submission, input.payload);
            }
            if (result.error?.code === "54000")
                return json(429, {error: "rate_limited"});
            if (result.error?.message === "Website enquiry retry conflict")
                return json(409, {error: "retry_conflict"});
            if (result.error?.code === "22023")
                return json(400, {error: "invalid_request"});
            if (
                result.error ||
                typeof result.data !== "string" ||
                !uuid.test(result.data)
            )
                return json(503, {error: "delivery_unavailable"});
            // An external sender receives its own receipt only, never an internal
            // customer ID, matching organisation, contact details or management state.
            return json(202, {received: true, receipt});
        } catch {
            return json(503, {error: "delivery_unavailable"});
        }
    };
}
