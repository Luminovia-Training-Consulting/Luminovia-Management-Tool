/** Structured Edge Function request timing without inspecting headers, URLs, bodies or errors. */
type Level = "info" | "warn" | "error";
export type RequestDiagnostic = (level: Level, event: string) => void;
type Handler = (request: Request, diagnostic: RequestDiagnostic) => Response | Promise<Response>;
const knownMethods = new Set(["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"]);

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
            const response = await handle(request, (level, event) =>
                write(level, {event, duration_ms: Math.round(performance.now() - start)})
            );
            const {status} = response;
            write(status >= 500 ? "error" : status >= 400 ? "warn" : "info", {
                event: "request_completed",
                status,
                duration_ms: Math.round(performance.now() - start),
            });
            return response;
        } catch (error) {
            write("error", {
                event: "request_failed",
                duration_ms: Math.round(performance.now() - start),
            });
            throw error;
        }
    };
}
