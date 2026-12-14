import { workerRequest } from "../_shared/native.ts";
import type { Route } from "./handler.ts";

const methods = new Set(["GET", "PUT", "PATCH", "DELETE", "OPTIONS"]);
const tokenOps = new Set(["token_planning_targets", "token_planning_plan"]);
const pathPattern = /^\/(?:functions\/v1\/)?portal-api\/v1\/([a-z][a-z0-9_]*)$/;
const missing: Route = {
  operation: null,
  allowed: [],
  token: false,
  fields: [],
  error: "not_found",
};

// Only public static route metadata is reusable. Every authorization and
// every request carrying action, record or version fields must run afresh.
const reads = new Map<string, { route: Route; expires: number }>();

export async function nativeRoute(
  path: string,
  method: string,
  origin: boolean,
  fields?: Record<string, unknown>,
): Promise<Route> {
  const operation = pathPattern.exec(path)?.[1];
  if (!operation || operation.length > 128) return missing;
  const reusable = method === "GET" && !fields && !tokenOps.has(operation);
  const cached = reusable && reads.get(operation);
  if (cached && cached.expires > performance.now()) return cached.route;
  const result = await workerRequest<Route>(
    "platform",
    "portal_route",
    JSON.stringify({ path, method, origin, fields }),
  );
  const value = result.data;
  if (result.error || !value) throw new Error("route_unavailable");
  if (value.error === "not_found" && value.operation === null) return missing;
  if (
    value.operation !== operation || value.token !== tokenOps.has(operation) ||
    !Array.isArray(value.allowed) ||
    !value.allowed.every((m) => methods.has(m)) ||
    !Array.isArray(value.fields) || value.fields.length > 3 ||
    !value.fields.every((f) =>
      typeof f === "string" && /^[a-z][a-z0-9_]{0,79}$/.test(f)
    ) ||
    !(value.error === null || typeof value.error === "string")
  ) {
    throw new Error("invalid_route");
  }
  if (
    reusable && value.error === null && !value.fields.length &&
    value.allowed.includes("GET")
  ) {
    if (reads.size >= 512) reads.clear();
    reads.set(operation, { route: value, expires: performance.now() + 30_000 });
  }
  return value;
}
