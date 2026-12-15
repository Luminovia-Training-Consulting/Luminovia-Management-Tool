/** LTI Advantage tool authentication and Names and Role Provisioning Service. */
import { boundedBytes, RequestBodyTooLarge } from "../_shared/bounded-body.ts";
import {
  bounded,
  toolJwt,
  type ToolRegistration,
  uuid,
  uuidPattern,
} from "./tool-jwt.ts";
import {
  type AgsBackend,
  agsScopes,
  createAgsRoute,
} from "./ags.ts";

import { projectProtocol, ProtocolUnavailable } from "./protocol.ts";
import { storageOnly } from "../_shared/native.ts";

const legacyGrant = storageOnly
  ? undefined
  : (await import("./ags-legacy.ts")).legacyGrant;

const utf8 = new TextDecoder("utf-8", { fatal: true });
const membershipsPath = new RegExp(
  `^/learning-lti/memberships/(${uuidPattern})$`,
  "i",
);
const nrpsScope =
  "https://purl.imsglobal.org/spec/lti-nrps/scope/contextmembership.readonly";
const membershipType =
  "application/vnd.ims.lti-nrps.v2.membershipcontainer+json";
const roles = ["Instructor", "Learner"];
type Member = { user_id: string; status: "Active"; roles: string[] };
type Memberships = {
  context_id: string;
  members: Member[];
  next_after?: string | null;
  message?: Record<string, unknown>[];
  resource_custom?: Record<string, string>;
};
export type RosterInput = {
  roleName: string | null;
  role: string | null;
  after: string | null;
  limit: number;
  rlid: string | null;
};

export type AdvantageBackend = {
  ags?: AgsBackend;
  nativeQuery?: boolean;
  normalizeRosterInput?: (
    query: [string, string][],
  ) => Promise<RosterInput | null>;
  registration: (
    client: string,
    deployment: string | null,
  ) => Promise<ToolRegistration | null>;
  issueToken: (
    registration: ToolRegistration,
    assertionId: string,
    assertionExpiry: string,
    scopes: string[],
  ) => Promise<string | null | {
    access_token: string;
    token_type: "Bearer";
    expires_in: number;
    scope: string;
  }>;
  memberships: (
    deployment: string,
    token: string,
    role: string | null,
    after: string | null,
    limit: number,
    resourceLink: string | null,
  ) => Promise<Memberships | null | false>;
};

function response(status: number, body: object, additional?: HeadersInit) {
  const headers = new Headers(additional);
  if (!headers.has("Content-Type")) {
    headers.set("Content-Type", "application/json");
  }
  headers.set("Cache-Control", "no-store");
  headers.set("Pragma", "no-cache");
  headers.set("Referrer-Policy", "no-referrer");
  headers.set("X-Content-Type-Options", "nosniff");
  return new Response(JSON.stringify(body), { status, headers });
}

/** Return null only for unrelated routes, which retain their normal Auth and CORS handling. */
export function createLtiAdvantage(base: string, backend: AdvantageBackend) {
  const endpoint = new URL(base);
  if (
    endpoint.protocol !== "https:" || endpoint.username || endpoint.password ||
    endpoint.search || endpoint.hash ||
    !endpoint.pathname.endsWith("/functions/v1/learning-lti")
  ) throw new Error("invalid_lti_service_url");

  const tokenEndpoint = `${endpoint.href}/token`;
  const agsRoute = backend.ags &&
    createAgsRoute(endpoint.href, backend.ags, backend.nativeQuery);
  const offeredScopes = backend.ags ? [nrpsScope, ...agsScopes] : [nrpsScope];

  async function token(request: Request) {
    if (
      request.headers.get("content-type")?.split(";", 1)[0].trim()
        .toLowerCase() !==
        "application/x-www-form-urlencoded"
    ) return response(400, { error: "invalid_request" });
    const form = new URLSearchParams(
      utf8.decode(await boundedBytes(request, 12_288)),
    );
    const fields = [
      "grant_type",
      "client_assertion_type",
      "client_assertion",
      "scope",
    ];
    if (fields.some((field) => form.getAll(field).length !== 1)) {
      return response(400, { error: "invalid_request" });
    }
    // Never pass the client assertion, form or authorization header to the planner.
    const fieldsForGrant = {
      grant: form.get("grant_type")!,
      assertion_type: form.get("client_assertion_type")!,
      scope: form.get("scope")!,
      grades: !!backend.ags,
    };
    const plan = backend.nativeQuery
      ? await projectProtocol<
        { scopes: string[] } | { error: "unsupported_grant_type" | "invalid_request" | "invalid_scope" }
      >("service_grant", fieldsForGrant)
      : (await import("./advantage-legacy.ts")).serviceGrant(fieldsForGrant, offeredScopes);
    if ("error" in plan) return response(400, { error: plan.error });
    const { scopes } = plan;
    if (
      !Array.isArray(scopes) || scopes.length < 1 || scopes.length > offeredScopes.length ||
      scopes.some((scope) => !offeredScopes.includes(scope))
    ) throw new ProtocolUnavailable();
    const assertion = form.get("client_assertion");
    const verified = bounded(assertion, 8192)
      ? await toolJwt(assertion, tokenEndpoint, backend.registration).catch(
        () => null,
      )
      : null;
    const claims = verified?.claims;
    const accessToken =
      verified && claims?.iss === claims?.sub && bounded(claims?.jti, 255)
        ? await backend.issueToken(
          verified.registration,
          claims.jti,
          verified.expiresAt,
          scopes,
        )
        : null;
    if (!accessToken) return response(400, { error: "invalid_client" });
    if (typeof accessToken === "string" && !backend.nativeQuery) {
      const legacy = await import("./advantage-legacy.ts");
      return response(200, legacy.tokenResponse(accessToken, scopes));
    }
    if (
      typeof accessToken !== "object" || accessToken.token_type !== "Bearer" ||
      typeof accessToken.access_token !== "string" ||
      !/^[0-9a-f]{64}$/.test(accessToken.access_token) ||
      !Number.isSafeInteger(accessToken.expires_in) || accessToken.expires_in <= 0 ||
      accessToken.scope !== scopes.join(" ")
    ) return response(503, { error: "service_unavailable" });
    const { access_token, token_type, expires_in, scope } = accessToken;
    return response(200, { access_token, token_type, expires_in, scope });
  }

  async function memberships(request: Request, deployment: string) {
    const authorization = request.headers.get("authorization");
    const credential = /^Bearer ([0-9a-f]{64})$/i.exec(authorization ?? "")
      ?.[1];
    if (!credential) {
      return response(401, { error: "invalid_token" }, {
        "WWW-Authenticate": "Bearer",
      });
    }
    const search = new URL(request.url).searchParams;
    let parsed: RosterInput | null;
    if (backend.nativeQuery) {
      try {
        if (!backend.normalizeRosterInput) {
          return response(503, { error: "service_unavailable" });
        }
        parsed = await backend.normalizeRosterInput(
          [...search.entries()],
        );
      } catch {
        return response(503, { error: "service_unavailable" });
      }
      if (parsed === null) return response(400, { error: "invalid_request" });
      if (
        !parsed || typeof parsed !== "object" ||
        Object.keys(parsed).length !== 5 ||
        (parsed.roleName !== null &&
          (typeof parsed.roleName !== "string" ||
            parsed.roleName.length > 500)) ||
        (parsed.role !== null && !roles.includes(parsed.role)) ||
        (parsed.after !== null &&
          (typeof parsed.after !== "string" || !uuid.test(parsed.after))) ||
        !Number.isInteger(parsed.limit) || parsed.limit < 1 ||
        parsed.limit > 200 ||
        (parsed.rlid !== null &&
          (typeof parsed.rlid !== "string" || !uuid.test(parsed.rlid)))
      ) {
        return response(503, { error: "service_unavailable" });
      }
    } else {
      parsed = (await import("./advantage-legacy.ts")).parseRosterInput(search);
      if (!parsed) return response(400, { error: "invalid_request" });
    }
    const { roleName, role, after, limit, rlid } = parsed;

    const roster = await backend.memberships(
      deployment,
      credential,
      role,
      after,
      limit,
      rlid,
    );
    if (roster === false) {
      return response(403, { error: "invalid_resource_link" });
    }
    if (!roster) {
      return response(401, { error: "invalid_token" }, {
        "WWW-Authenticate": "Bearer",
      });
    }
    const canonical = new URL(`${endpoint.href}/memberships/${deployment}`);
    if (roleName !== null) canonical.searchParams.set("role", roleName);
    if (rlid !== null) canonical.searchParams.set("rlid", rlid);
    const { page, cursor, message } = backend.nativeQuery
      ? { page: roster.members, cursor: roster.next_after, message: roster.message }
      : (await import("./advantage-legacy.ts")).rosterPage(roster, limit, rlid);
    if (
      page.length > limit || cursor === undefined ||
      (cursor !== null && (page.length !== limit || !uuid.test(cursor) ||
        cursor !== page.at(-1)?.user_id)) ||
      (rlid !== null && (!Array.isArray(message) || message.length !== 1))
    ) return response(503, { error: "service_unavailable" });
    const headers = new Headers({ "Content-Type": membershipType });
    if (cursor !== null) {
      const next = new URL(canonical);
      next.searchParams.set("limit", String(limit));
      next.searchParams.set("after", cursor);
      headers.set("Link", `<${next.href}>; rel="next"`);
    }
    return response(200, {
      id: canonical.href,
      context: { id: roster.context_id },
      members: rlid === null ? page : page.map((member) => ({
        ...member,
        message,
      })),
    }, headers);
  }

  return {
    claims(
      launch: {
        id: string;
        nrps_enabled?: boolean;
        ags_enabled?: boolean;
        ags_lineitem?: string;
        registration_scopes?: string[];
        service_claims?: {
          roster: boolean;
          ags?: { scope: string[]; lineitems: string; lineitem?: string };
        };
      },
    ) {
      const projection = launch.service_claims ??
        legacyGrant?.(launch, agsScopes, nrpsScope);
      if (!projection || typeof projection.roster !== "boolean") {
        throw new Error("invalid_lti_projection");
      }
      const ags = projection.ags;
      const collection = `/ags/${launch.id}/lineitems`;
      if (
        ags && (!launch.ags_enabled || ags.lineitems !== collection ||
          !Array.isArray(ags.scope) || !ags.scope.length ||
          ags.scope.some((scope) =>
            !agsScopes.includes(scope) ||
            (launch.registration_scopes &&
              !launch.registration_scopes.includes(scope))
          ) ||
          (ags.lineitem !== undefined && (!launch.ags_lineitem ||
            ags.lineitem !== `${collection}/${launch.ags_lineitem}`)))
      ) {
        throw new Error("invalid_lti_projection");
      }
      const roster = projection.roster && launch.nrps_enabled &&
          (!launch.registration_scopes ||
            launch.registration_scopes.includes(nrpsScope))
        ? {
          "https://purl.imsglobal.org/spec/lti-nrps/claim/namesroleservice": {
            context_memberships_url:
              `${endpoint.href}/memberships/${launch.id}`,
            service_versions: ["2.0"],
          },
        }
        : {};
      return {
        ...roster,
        ...(backend.ags && ags
          ? {
            "https://purl.imsglobal.org/spec/lti-ags/claim/endpoint": {
              scope: ags.scope,
              lineitems: endpoint.href + ags.lineitems,
              ...(ags.lineitem
                ? { lineitem: endpoint.href + ags.lineitem }
                : {}),
            },
          }
          : {}),
      };
    },
    async route(request: Request, path: string) {
      try {
        if (path === "/learning-lti/token" && request.method === "POST") {
          return await token(request);
        }
        const deployment = membershipsPath.exec(path)?.[1];
        if (deployment && request.method === "GET") {
          return await memberships(request, deployment);
        }
        return await agsRoute?.(request, path) ?? null;
      } catch (error) {
        if (error instanceof ProtocolUnavailable) {
          return response(503, { error: "service_unavailable" });
        }
        return response(error instanceof RequestBodyTooLarge ? 413 : 400, {
          error: "invalid_request",
        });
      }
    },
  };
}
