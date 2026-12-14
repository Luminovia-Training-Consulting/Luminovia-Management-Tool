import {storageOnly} from "../_shared/native.ts";
import {withRequestLogging} from "../_shared/request-logging.ts";
import {createClient} from "npm:@supabase/supabase-js@2.119.0";
import {createCalendarFeedHandler} from "./handler.ts";

// Caddy terminates calendar subscriptions at the Rust reader. Do not
// process a private feed token or form a service client on direct calls.
if (storageOnly) {
    Deno.serve(withRequestLogging("calendar-feed", () => new Response(null, {
        status: 503,
        headers: {"Cache-Control": "private, no-store", "Referrer-Policy": "no-referrer"},
    })));
} else {
    const service = createClient(
        Deno.env.get("SUPABASE_URL") ?? "",
        Deno.env.get("SUPABASE_SERVICE_ROLE_KEY") ?? "",
        {auth: {persistSession: false, autoRefreshToken: false}},
    );
    Deno.serve(withRequestLogging("calendar-feed", createCalendarFeedHandler({
        snapshot: async (hash, signal) => {
            const {data, error} = await service.rpc(
                "calendar_subscription_snapshot",
                {p_token_hash: hash},
            ).abortSignal(signal);
            if (error) throw new Error("calendar_unavailable");
            return data;
        },
    })));
}
