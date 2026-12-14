import {
  portalHttpActions,
  type PortalHttpMethod,
} from "../_shared/portal-http-methods.ts";

const pathPattern = /^\/(?:functions\/v1\/)?portal-api\/v1\/([a-z][a-z0-9_]*)$/;
const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const accountTokenMethods = {
  token_planning_targets: "GET",
  token_planning_plan: "PATCH",
} as const;

export function legacyRoute(
  path: string,
  method: string,
  origin: boolean,
  operations: Readonly<Record<string, PortalHttpMethod>>,
  putTargets: Readonly<Record<string, string>>,
  putVersions: Readonly<Record<string, string>>,
  fields?: Record<string, unknown>,
): {
  operation: string | null;
  allowed: string[];
  token: boolean;
  fields: string[];
  error: string | null;
} {
  const operation = pathPattern.exec(path)?.[1] ?? null;
  if (!operation) {
    return {
      operation: null,
      allowed: [],
      token: false,
      fields: [],
      error: "not_found",
    };
  }
  const tokenMethod = Object.hasOwn(accountTokenMethods, operation)
    ? accountTokenMethods[operation as keyof typeof accountTokenMethods]
    : undefined;
  const actions = Object.hasOwn(portalHttpActions, operation)
    ? portalHttpActions[operation]
    : undefined;
  const allowed = tokenMethod
    ? [tokenMethod]
    : actions
    ? Object.keys(actions)
    : Object.hasOwn(operations, operation)
    ? [operations[operation]]
    : [];
  if (!allowed.length) {
    return {
      operation: null,
      allowed: [],
      token: false,
      fields: [],
      error: "not_found",
    };
  }
  const fullAllowed = [...allowed, "OPTIONS"];
  const noFields: string[] = [];
  if (method === "OPTIONS") {
    return {
      operation,
      allowed: fullAllowed,
      token: Boolean(tokenMethod),
      fields: noFields,
      error: null,
    };
  }
  if (tokenMethod && origin) {
    return {
      operation,
      allowed: fullAllowed,
      token: true,
      fields: noFields,
      error: "browser_origin_denied",
    };
  }
  if (!allowed.includes(method as PortalHttpMethod)) {
    return {
      operation,
      allowed: fullAllowed,
      token: Boolean(tokenMethod),
      fields: noFields,
      error: "method_not_allowed",
    };
  }
  const action = method === "GET"
    ? undefined
    : actions?.[method as Exclude<PortalHttpMethod, "GET">];
  const relevant: string[] = [];
  if (action) relevant.push(action.argument);
  const targetField = action?.target ??
    (method === "PUT" ? putTargets[operation] : undefined);
  if (targetField) relevant.push(targetField);
  const versionField = action?.version ??
    (method === "PUT" ? putVersions[operation] : undefined);
  if (versionField) relevant.push(versionField);
  if (action) {
    if (
      fields &&
      !action.values.some((value) => fields[action.argument] === value)
    ) {
      return {
        operation,
        allowed: fullAllowed,
        token: Boolean(tokenMethod),
        fields: relevant,
        error: "action_not_allowed",
      };
    }
  }
  if (targetField) {
    if (fields) {
      const target = fields[targetField];
      if (typeof target !== "string" || !uuid.test(target)) {
        return {
          operation,
          allowed: fullAllowed,
          token: Boolean(tokenMethod),
          fields: relevant,
          error: "existing_record_id_required",
        };
      }
    }
  }
  if (versionField) {
    if (fields) {
      const version = fields[versionField];
      if (
        typeof version !== "number" || !Number.isSafeInteger(version) ||
        version < 1
      ) {
        return {
          operation,
          allowed: fullAllowed,
          token: Boolean(tokenMethod),
          fields: relevant,
          error: "existing_record_version_required",
        };
      }
    }
  }
  return {
    operation,
    allowed: fullAllowed,
    token: Boolean(tokenMethod),
    fields: relevant,
    error: null,
  };
}

// This module is excluded from storage-only releases. A native request never
// retries here, even if the caller disconnects during a mutation.
export function legacyRpc(
  transport: typeof fetch,
  backend: string,
  rpc: string,
  headers: Record<string, string>,
  body: string,
  signal: AbortSignal,
) {
  return transport(`${backend}/rest/v1/rpc/${rpc}`, {
    method: "POST",
    headers: { ...headers, "Content-Type": "application/json" },
    body,
    redirect: "error",
    signal,
  });
}
