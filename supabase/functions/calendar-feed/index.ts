import {storageOnly} from "../_shared/native.ts";
import {withRequestLogging} from "../_shared/request-logging.ts";

// Caddy terminates calendar subscriptions at the Rust reader. Keep strict
// releases free of the legacy handler and service-role client import graph.
if (storageOnly) {
    Deno.serve(withRequestLogging("calendar-feed", () => new Response(null, {
        status: 503,
        headers: {"Cache-Control": "private, no-store", "Referrer-Policy": "no-referrer"},
    })));
} else {
    const {serveLegacyCalendarFeed} = await import("./legacy.ts");
    serveLegacyCalendarFeed();
}
