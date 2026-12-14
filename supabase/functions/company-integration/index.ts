import { withRequestLogging } from "../_shared/request-logging.ts";
import { boundedBytes } from "../_shared/bounded-body.ts";
import { nativeWorkerEnabled, workerRequest } from "../_shared/native.ts";

if (!nativeWorkerEnabled("integration")) {
  await import("./legacy.ts");
} else {
  const decoder = new TextDecoder("utf-8", { fatal: true });
  Deno.serve(withRequestLogging("company-integration", async (request) => {
    const url = new URL(request.url);
    let body: string | null = "";
    if (request.method === "POST") {
      try {
        body = decoder.decode(await boundedBytes(request, 512));
      } catch {
        body = null;
      }
    }
    const input = {
      method: request.method,
      path: url.pathname,
      origin: request.headers.has("origin"),
      authorization: request.headers.get("authorization") ?? "",
      search: url.search,
      content_type: request.headers.get("content-type") ?? "",
      body,
    };
    try {
      const { data, error } = await workerRequest<{
        status: number;
        body: Record<string, unknown>;
        allow?: string;
        retry_after?: string;
      }>("integration", "company_integration_http", JSON.stringify(input));
      if (error || !data || !Number.isInteger(data.status) || !data.body || typeof data.body !== "object") {
        return Response.json({ error: "integration_unavailable" }, {
          status: 503,
          headers: { "cache-control": "no-store", "x-content-type-options": "nosniff" },
        });
      }
      const headers = new Headers({
        "cache-control": "no-store",
        "x-content-type-options": "nosniff",
      });
      if (data.allow) headers.set("allow", data.allow);
      if (data.retry_after) headers.set("retry-after", data.retry_after);
      return Response.json(data.body, { status: data.status, headers });
    } catch {
      return Response.json({ error: "integration_unavailable" }, {
        status: 503,
        headers: { "cache-control": "no-store", "x-content-type-options": "nosniff" },
      });
    }
  }));
}
