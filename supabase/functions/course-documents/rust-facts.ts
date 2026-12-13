import {boundedBytes} from "../_shared/bounded-body.ts";

/** Keep the pre-render and release checks on the same backend. The only
 * credential sent to the configured site is the authenticated user token. */
export async function assignmentFacts(token: string, args: Record<string, unknown>) {
    const origin = new URL(Deno.env.get("PORTAL_APP_ORIGIN") ?? "");
    const base = new URL(Deno.env.get("SUPABASE_PUBLIC_URL") ?? "");
    if (origin.protocol !== "https:" || base.origin !== origin.origin ||
        base.username || base.password || base.search || base.hash ||
        base.pathname.replace(/\/$/, "") !== "/backend") {
        throw new Error("document_unavailable");
    }
    const response = await fetch(new URL("/backend/rest/v1/rpc/assignment_confirmation", origin), {
        method: "POST",
        headers: {authorization: `Bearer ${token}`, "content-type": "application/json"},
        body: JSON.stringify(args),
        redirect: "error",
        signal: AbortSignal.timeout(12000),
    });
    if (!response.ok) {
        await response.body?.cancel();
        return {data: null, error: "document_unavailable"};
    }
    const raw = await boundedBytes(response, 2 * 1024 * 1024);
    const data = JSON.parse(new TextDecoder().decode(raw));
    if (data?.data?.claim_id !== args.p_claim_id?.toString().toLowerCase() ||
        data?.data?.type !== "assignment_confirmation" ||
        typeof data.hash !== "string" || !/^[0-9a-f]{64}$/.test(data.hash)) {
        throw new Error("document_unavailable");
    }
    return {data, error: null};
}
