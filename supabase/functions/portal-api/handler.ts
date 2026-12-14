/** Forward reviewed Portal HTTP aliases under the live caller session and provide safe, correlated diagnostics. */
import { boundedBytes, RequestBodyTooLarge } from "../_shared/bounded-body.ts";
import type { RequestDiagnostic } from "../_shared/request-logging.ts";

import type { PortalHttpMethod } from "../_shared/portal-http-methods.ts";

export interface Route {
  operation: string | null;
  allowed: string[];
  token: boolean;
  fields: string[];
  error: string | null;
}
type Resolver = (
  path: string,
  method: string,
  origin: boolean,
  fields?: Record<string, unknown>,
) => Promise<Route>;

interface PortalHttpDependencies {
  backend: string;
  publicKey: string;
  serviceKey?: string;
  origins: readonly string[];
  resolveRoute?: Resolver;
  operations?: Readonly<Record<string, PortalHttpMethod>>;
  putTargets?: Readonly<Record<string, string>>;
  putVersions?: Readonly<Record<string, string>>;
  transport?: typeof fetch;
  nativeAccount?: (raw: string) => Promise<Response>;
  nativeCaller?: (
    token: string,
    operation: string,
    raw: string,
    signal: AbortSignal,
  ) => Promise<Response>;
}

const inputLimit = 1024 * 1024;
const queryLimit = 16 * 1024;
const upstreamErrorLimit = 16 * 1024;
const nativeCodePattern = /^(?:[A-Z0-9]{5}|PGRST[0-9]{3})$/;
const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const accountTokenPattern =
  /^Bearer lvp_([0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12})_([0-9a-f]{64})$/;

/** Hash opaque credentials before they reach PostgREST or database diagnostics. */
async function tokenDigest(secret: string) {
  const buffer = await crypto.subtle.digest(
    "SHA-256",
    new TextEncoder().encode(secret),
  );
  return Array.from(
    new Uint8Array(buffer),
    (byte) => byte.toString(16).padStart(2, "0"),
  ).join("");
}

/** A scoped native failure commits the token's rate budget before being translated to HTTP. */
function accountTokenErrorStatus(code: string) {
  if (/^PT[45]\d{2}$/.test(code)) return Number(code.slice(2));
  if (code === "42501") return 403;
  if (code === "P0002") return 404;
  if (code === "40001" || code === "23505") return 409;
  if (code.startsWith("22") || code.startsWith("23")) return 400;
  return 500;
}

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

/** Send native sessions and restricted account credentials through separate authorization paths. */
export function createPortalHttpHandler(deps: PortalHttpDependencies) {
  const resolve: Resolver = deps.resolveRoute ??
    (async (path, method, origin, fields) => {
      const { legacyRoute } = await import("./legacy-route.ts");
      return legacyRoute(
        path,
        method,
        origin,
        deps.operations ?? {},
        deps.putTargets ?? {},
        deps.putVersions ?? {},
        fields,
      );
    });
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
    const method = request.method;
    const route = (fields?: Record<string, unknown>) =>
      resolve(url.pathname, method, origin !== null, fields);
    let decision: Route;
    try {
      decision = await route();
    } catch {
      return respondError(503, "service_unavailable");
    }
    const { operation, token: tokenMethod, allowed } = decision;
    if (!operation || decision.error === "not_found") {
      return respondError(404, "not_found");
    }
    const error = (status: number, code: string) =>
      respondError(status, code, operation);
    if (
      decision.error === "browser_origin_denied" ||
      (tokenMethod && origin !== null)
    ) {
      return error(403, "browser_origin_denied");
    }
    const allow = allowed.join(", ");
    headers.set("Allow", allow);
    if (origin !== null) headers.set("Access-Control-Allow-Methods", allow);
    if (decision.error === "method_not_allowed" || !allowed.includes(method)) {
      return error(405, "method_not_allowed");
    }
    if (decision.error) return error(503, "service_unavailable");
    if (method === "OPTIONS") {
      return new Response(null, { status: 204, headers });
    }

    const bearer = request.headers.get("authorization");
    if (!bearer || !/^Bearer [^\s,]+$/i.test(bearer)) {
      return error(401, "authentication_required");
    }
    const accountToken = tokenMethod ? accountTokenPattern.exec(bearer) : null;
    if (tokenMethod ? !accountToken : /^Bearer lvp_/i.test(bearer)) {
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

    if (decision.fields.length) {
      // Only dispatch selectors cross the socket. The authenticated request
      // still receives the original JSON bytes, including decimal literals.
      const fields: Record<string, unknown> = Object.create(null);
      for (const key of decision.fields) {
        const value = input.args[key];
        fields[key] = typeof value === "boolean" || typeof value === "number" ||
            (typeof value === "string" && value.length <= 512)
          ? value
          : null;
      }
      try {
        const checked = await route(fields);
        if (
          checked.operation !== operation || checked.token !== tokenMethod ||
          checked.allowed.join(", ") !== allow ||
          checked.fields.join(",") !== decision.fields.join(",")
        ) {
          return error(503, "service_unavailable");
        }
        if (checked.error) {
          return [
              "action_not_allowed",
              "existing_record_id_required",
              "existing_record_version_required",
            ].includes(checked.error)
            ? error(400, checked.error)
            : error(503, "service_unavailable");
        }
      } catch {
        return error(503, "service_unavailable");
      }
    }

    // Scoped tokens commit their own metering. Mutations keep their receipt
    // semantics when a caller disconnects.
    const cancelRead = method === "GET" && !accountToken;
    const deadline = (ms: number) => {
      const timeout = AbortSignal.timeout(ms);
      return cancelRead ? AbortSignal.any([request.signal, timeout]) : timeout;
    };
    try {
      if (cancelRead) request.signal.throwIfAborted();
      const key = accountToken ? deps.serviceKey : deps.publicKey;
      if (!backend || (!key && !(accountToken && deps.nativeAccount))) {
        return error(503, "service_unavailable");
      }
      const upstreamHeaders = {
        apikey: key ?? "",
        Authorization: accountToken ? `Bearer ${key}` : bearer,
        Accept: "application/json",
      };
      let rpc = operation;
      let body = input.body;
      if (accountToken) {
        // Only this operation receives a digest. The backend verifies the
        // token and dispatches its own allowlist in the same transaction.
        rpc = "use_account_api_token";
        const dispatch = JSON.stringify({
          p_id: accountToken[1],
          p_secret_hash: await tokenDigest(accountToken[2]),
          p_operation: operation,
        });
        // The validated input is already a complete JSON object. Preserve its
        // exact numeric literals for PostgreSQL, as with native session calls.
        body = `${dispatch.slice(0, -1)},"p_input":${input.body}}`;
      } else {
        const identity = await transport(`${backend}/auth/v1/user`, {
          headers: upstreamHeaders,
          redirect: "error",
          signal: deadline(8_000),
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
      }

      if (cancelRead) request.signal.throwIfAborted();
      const result = accountToken && deps.nativeAccount
        ? await deps.nativeAccount(body)
        : !accountToken && deps.nativeCaller
        ? await deps.nativeCaller(bearer.slice(7), rpc, body, deadline(45_000))
        : await transport(`${backend}/rest/v1/rpc/${rpc}`, {
          method: "POST",
          headers: {
            ...upstreamHeaders,
            "Content-Type": "application/json",
          },
          body,
          redirect: "error",
          signal: deadline(45_000),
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
        if (accountToken && status === 429) headers.set("Retry-After", "60");
        diagnostic?.(status >= 500 ? "error" : "warn", "rpc_rejected", {
          operation,
          status,
        });
        return Response.json(code ? { code } : { error: "request_rejected" }, {
          status,
          headers,
        });
      }
      if (accountToken) {
        const payload: unknown = await result.json();
        if (!payload || typeof payload !== "object" || Array.isArray(payload)) {
          return error(502, "upstream_unavailable");
        }
        if ("error" in payload) {
          const code = payload.error;
          if (typeof code !== "string" || !nativeCodePattern.test(code)) {
            return error(502, "upstream_unavailable");
          }
          const status = accountTokenErrorStatus(code);
          if (status === 429) headers.set("Retry-After", "60");
          diagnostic?.(status >= 500 ? "error" : "warn", "rpc_rejected", {
            operation,
            status,
          });
          return Response.json({ code }, { status, headers });
        }
        diagnostic?.("info", "rpc_completed", { operation, status: 200 });
        return Response.json(payload, { headers });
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
