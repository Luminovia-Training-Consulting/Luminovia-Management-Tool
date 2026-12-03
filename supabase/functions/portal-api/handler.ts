/** Forward reviewed Portal HTTP aliases under the live caller session and provide safe, correlated diagnostics. */
import { boundedBytes, RequestBodyTooLarge } from "../_shared/bounded-body.ts";
import type { RequestDiagnostic } from "../_shared/request-logging.ts";

import {
  portalHttpActions,
  type PortalHttpMethod,
} from "../_shared/portal-http-methods.ts";

interface PortalHttpDependencies {
  backend: string;
  publicKey: string;
  origins: readonly string[];
  operations: Readonly<Record<string, PortalHttpMethod>>;
  putTargets: Readonly<Record<string, string>>;
  putVersions: Readonly<Record<string, string>>;
  transport?: typeof fetch;
}

const inputLimit = 1024 * 1024;
const queryLimit = 16 * 1024;
const upstreamErrorLimit = 16 * 1024;
const nativeCodePattern = /^(?:[A-Z0-9]{5}|PGRST[0-9]{3})$/;
const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const pathPattern = /^\/(?:functions\/v1\/)?portal-api\/v1\/([a-z][a-z0-9_]*)$/;

async function argumentsFor(
  request: Request,
  url: URL,
): Promise<{ args: Record<string, unknown>; body: string }> {
  let body = "{}";
  if (request.method === "GET") {
    if (url.search.length > queryLimit) throw new RequestBodyTooLarge();
    const parameters = [...url.searchParams];
    if (
      parameters.length > 1 ||
      (parameters.length === 1 && parameters[0][0] !== "input")
    ) {
      throw new Error("invalid_request");
    }
    if (parameters.length) body = parameters[0][1];
  } else {
    if (url.search) throw new Error("invalid_request");
    if (request.body) {
      if (
        request.headers.get("content-type")?.split(";")[0].trim()
          .toLowerCase() !== "application/json"
      ) {
        throw new Error("unsupported_media_type");
      }
      body = new TextDecoder("utf-8", { fatal: true }).decode(
        await boundedBytes(request, inputLimit),
      );
    }
  }
  const input: unknown = JSON.parse(body);
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    throw new Error("invalid_request");
  }
  return { args: input as Record<string, unknown>, body };
}

/** Preserve stable native codes for callers and discard provider detail, hint and message fields. */
async function upstreamErrorCode(
  result: Response,
): Promise<string | undefined> {
  try {
    // Check incoming bytes before JSON parsing. Cancellation never exposes provider content.
    const bytes = await boundedBytes(result, upstreamErrorLimit);
    const body: unknown = JSON.parse(new TextDecoder().decode(bytes));
    if (
      body && typeof body === "object" && "code" in body &&
      typeof body.code === "string" && nativeCodePattern.test(body.code)
    ) return body.code;
  } catch {
    void result.body?.cancel().catch(() => undefined);
  }
}

/** Serve the documented aliases using only the current caller's native RPC authority. */
export function createPortalHttpHandler(deps: PortalHttpDependencies) {
  const transport = deps.transport ?? fetch;
  const backend = deps.backend.replace(/\/+$/, "");
  return async (
    request: Request,
    diagnostic?: RequestDiagnostic,
    requestId: string = crypto.randomUUID(),
  ): Promise<Response> => {
    const origin = request.headers.get("origin");
    const headers = new Headers({
      "Cache-Control": "no-store, private",
      "Referrer-Policy": "no-referrer",
      "X-Content-Type-Options": "nosniff",
      "X-Request-Id": requestId,
      "Vary": "Origin",
    });
    const respondError = (status: number, code: string, operation?: string) => {
      diagnostic?.(status >= 500 ? "error" : "warn", code, {
        operation,
        status,
      });
      return Response.json({ error: code }, { status, headers });
    };
    if (origin !== null) {
      if (!deps.origins.includes(origin)) {
        return respondError(403, "origin_not_allowed");
      }
      headers.set("Access-Control-Allow-Origin", origin);
      headers.set("Access-Control-Expose-Headers", "Allow, X-Request-Id");
      headers.set(
        "Access-Control-Allow-Headers",
        "authorization,apikey,content-type,x-client-info",
      );
    }

    const url = new URL(request.url);
    const operation = pathPattern.exec(url.pathname)?.[1];
    if (!operation) return respondError(404, "not_found");
    const actions = Object.hasOwn(portalHttpActions, operation)
      ? portalHttpActions[operation]
      : undefined;
    const allowed = actions
      ? Object.keys(actions)
      : Object.hasOwn(deps.operations, operation)
      ? [deps.operations[operation]]
      : [];
    if (!allowed.length) return respondError(404, "not_found");
    // Operation names enter diagnostics only after matching the server's registry.
    const error = (status: number, code: string) =>
      respondError(status, code, operation);
    const method = request.method as PortalHttpMethod;
    const allow = [...allowed, "OPTIONS"].join(", ");
    headers.set("Allow", allow);
    if (origin !== null) {
      headers.set("Access-Control-Allow-Methods", allow);
    }
    if (request.method === "OPTIONS") {
      return new Response(null, { status: 204, headers });
    }
    if (!allowed.includes(method)) return error(405, "method_not_allowed");

    const bearer = request.headers.get("authorization");
    if (!bearer || !/^Bearer [^\s,]+$/i.test(bearer)) {
      return error(401, "authentication_required");
    }
    let input: Awaited<ReturnType<typeof argumentsFor>>;
    try {
      input = await argumentsFor(request, url);
    } catch (cause) {
      if (cause instanceof RequestBodyTooLarge) {
        return request.method === "GET"
          ? error(414, "request_uri_too_large")
          : error(413, "request_too_large");
      }
      if (
        cause instanceof Error && cause.message === "unsupported_media_type"
      ) {
        return error(415, "unsupported_media_type");
      }
      return error(400, "invalid_request");
    }

    const action = method === "GET" ? undefined : actions?.[method];
    if (
      action &&
      !action.values.some((value) => input.args[action.argument] === value)
    ) {
      return error(400, "action_not_allowed");
    }

    const targetField = action?.target ??
      (method === "PUT" ? deps.putTargets[operation] : undefined);
    if (targetField) {
      const target = input.args[targetField];
      if (typeof target !== "string" || !uuid.test(target)) {
        return error(400, "existing_record_id_required");
      }
    }

    const versionField = action?.version ??
      (method === "PUT" ? deps.putVersions[operation] : undefined);
    if (versionField) {
      const version = input.args[versionField];
      if (
        typeof version !== "number" || !Number.isSafeInteger(version) ||
        version < 1
      ) {
        return error(400, "existing_record_version_required");
      }
    }

    const upstreamHeaders = {
      apikey: deps.publicKey,
      Authorization: bearer,
      Accept: "application/json",
    };
    try {
      if (!backend || !deps.publicKey) return error(503, "service_unavailable");
      const identity = await transport(`${backend}/auth/v1/user`, {
        headers: upstreamHeaders,
        redirect: "error",
        signal: AbortSignal.timeout(8_000),
      });
      if ([400, 401, 403].includes(identity.status)) {
        await identity.body?.cancel();
        return error(401, "authentication_required");
      }
      if (!identity.ok) {
        await identity.body?.cancel();
        return error(503, "service_unavailable");
      }
      const user: unknown = await identity.json();
      if (
        !user || typeof user !== "object" || !("id" in user) ||
        typeof user.id !== "string" || !uuid.test(user.id)
      ) {
        return error(401, "authentication_required");
      }

      const result = await transport(`${backend}/rest/v1/rpc/${operation}`, {
        method: "POST",
        headers: {
          ...upstreamHeaders,
          "Content-Type": "application/json",
        },
        body: input.body,
        redirect: "error",
        signal: AbortSignal.timeout(45_000),
      });
      if (result.status === 204) {
        diagnostic?.("info", "rpc_completed", { operation, status: 204 });
        return new Response(null, { status: 204, headers });
      }
      if (
        result.headers.get("content-type")?.split(";")[0].trim()
          .toLowerCase() !== "application/json"
      ) {
        await result.body?.cancel();
        return error(502, "upstream_unavailable");
      }
      if (!result.ok) {
        const code = await upstreamErrorCode(result);
        const status = result.status === 500 && code === "40001"
          ? 409
          : result.status;
        diagnostic?.(status >= 500 ? "error" : "warn", "rpc_rejected", {
          operation,
          status,
        });
        return Response.json(code ? { code } : { error: "request_rejected" }, {
          status,
          headers,
        });
      }
      diagnostic?.("info", "rpc_completed", {
        operation,
        status: result.status,
      });
      headers.set("Content-Type", "application/json");
      return new Response(result.body, { status: result.status, headers });
    } catch {
      return error(503, "service_unavailable");
    }
  };
}
