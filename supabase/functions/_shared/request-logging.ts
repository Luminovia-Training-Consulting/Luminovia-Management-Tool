/** Structured Edge Function request timing without inspecting headers, URLs, bodies or errors. */
type Level = "info" | "warn" | "error";
type RequestDiagnosticFields = { operation?: string; status?: number };

/** Emit a server-defined event and optionally a registered operation and HTTP status. */
export type RequestDiagnostic = (
    level: Level,
    event: string,
    fields?: RequestDiagnosticFields,
) => void;
type Handler = (
    request: Request,
    diagnostic: RequestDiagnostic,
    requestId: string,
) => Response | Promise<Response>;
const safeOperation = /^[a-z][a-z0-9_]{0,99}$/;
const knownMethods = new Set(["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"]);

/** Correlate events with an identifier generated here, independent of caller headers. */
export function withRequestLogging(service: string, handle: Handler) {
    return async (request: Request) => {
        const start = performance.now();
        const requestId = crypto.randomUUID();
        const method = knownMethods.has(request.method) ? request.method : "OTHER";
        const write = (level: Level, fields: Record<string, number | string>) => {
            console[level](JSON.stringify({
                timestamp: new Date().toISOString(),
                service,
                request_id: requestId,
                method,
                ...fields,
            }));
        };
        if (method !== "OPTIONS") write("info", {event: "request_started"});
        try {
            const diagnostic: RequestDiagnostic = (level, event, fields) => {
                const {operation, status} = fields ?? {};
                write(level, {
                    event,
                    ...(operation && safeOperation.test(operation) ? {operation} : {}),
                    ...(status !== undefined && Number.isInteger(status) && status >= 100 && status <= 599
                        ? {status}
                        : {}),
                    duration_ms: Math.round(performance.now() - start),
                });
            };
            const response = await handle(request, diagnostic, requestId);
            const {status} = response;
            write(status >= 500 ? "error" : status >= 400 ? "warn" : "info", {
                event: "request_completed",
                status,
                duration_ms: Math.round(performance.now() - start),
            });
            return response;
        } catch {
            write("error", {
                event: "request_failed",
                status: 500,
                duration_ms: Math.round(performance.now() - start),
            });
            // Contain the exception here because Deno's default handler logs its details.
            return new Response("Internal Server Error", {
                status: 500,
                headers: {
                    "Cache-Control": "no-store, private",
                    "Referrer-Policy": "no-referrer",
                    "X-Content-Type-Options": "nosniff",
                    "X-Request-Id": requestId,
                },
            });
        }
    };
}
