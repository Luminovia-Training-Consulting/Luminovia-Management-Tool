import { ltiClaim } from "./tool-jwt.ts";
import type { RosterInput } from "./advantage.ts";
const roles = ["Instructor", "Learner"];
const rolePrefix = "http://purl.imsglobal.org/vocab/lis/v2/membership#";
const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export function parseRosterInput(input: URLSearchParams): RosterInput | null {
  const readOnce = (name: string) => {
    const values = input.getAll(name);
    if (values.length > 1) throw new Error("query_parameter");
    return values[0] ?? null;
  };
  try {
    const roleName = readOnce("role");
    const role = roleName?.startsWith(rolePrefix)
      ? roleName.slice(rolePrefix.length)
      : roleName;
    const rlid = readOnce("rlid");
    const after = readOnce("after");
    const limitString = readOnce("limit") ?? "100";
    if (
      (role !== null && !roles.includes(role)) ||
      (after !== null && !uuid.test(after)) ||
      (rlid !== null && !uuid.test(rlid)) ||
      !/^(?:[1-9][0-9]?|1[0-9]{2}|200)$/.test(limitString)
    ) return null;
    return { roleName, role, after, limit: Number(limitString), rlid };
  } catch {
    return null;
  }
}

export function rosterPage<T extends { user_id: string }>(
  roster: { members: T[]; resource_custom?: Record<string, string> },
  limit: number,
  rlid: string | null,
) {
  const page = roster.members.slice(0, limit);
  return {
    page,
    cursor: roster.members.length > page.length ? page.at(-1)!.user_id : null,
    message: rlid === null ? undefined : [{
      [ltiClaim + "message_type"]: "LtiResourceLinkRequest",
      ...(roster.resource_custom &&
          Object.keys(roster.resource_custom).length > 0
        ? { [ltiClaim + "custom"]: roster.resource_custom }
        : {}),
    }],
  };
}

export function tokenResponse(access_token: string, scopes: string[]) {
  return { access_token, token_type: "Bearer", expires_in: 300, scope: scopes.join(" ") };
}

export function serviceGrant(
  input: { grant: string; assertion_type: string; scope: string },
  offered: string[],
): { scopes: string[] } | { error: string } {
  if (input.grant !== "client_credentials") return { error: "unsupported_grant_type" };
  if (input.assertion_type !== "urn:ietf:params:oauth:client-assertion-type:jwt-bearer") {
    return { error: "invalid_request" };
  }
  const scopes = Array.from(new Set(input.scope.trim().split(/ +/)));
  return scopes.some((scope) => !offered.includes(scope))
    ? { error: "invalid_scope" }
    : { scopes };
}
