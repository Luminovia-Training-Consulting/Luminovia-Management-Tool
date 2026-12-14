import {
  nativeProtocol,
  projectProtocol,
  ProtocolUnavailable,
} from "./protocol.ts";
/** Token-gated OIDC Dynamic Registration for reviewed, inactive course deployments. */
import { boundedJson, RequestBodyTooLarge } from "../_shared/bounded-body.ts";
import { agsScopes } from "./ags.ts";
import { bounded, uuid } from "./tool-jwt.ts";

const toolConfiguration =
  "https://purl.imsglobal.org/spec/lti-tool-configuration";
const platformConfiguration =
  "https://purl.imsglobal.org/spec/lti-platform-configuration";
const rosterScope =
  "https://purl.imsglobal.org/spec/lti-nrps/scope/contextmembership.readonly";
type Json = Record<string, unknown>;
const object = (value: unknown): value is Json =>
  !!value && typeof value === "object" && !Array.isArray(value);

export type RegistrationGrant = {
  course: string;
  initiation: string;
  jwks: string;
  key: Json;
  roster: boolean;
  grades: boolean;
};
export type ToolConfiguration = {
  title: string;
  login: string;
  redirect: string;
  jwks: string;
  target: string;
  picker: string | null;
  scopes: string[];
};

function https(value: unknown) {
  if (!bounded(value, 1500) || /[\s\\]/.test(value)) return null;
  const url = new URL(value);
  return url.protocol === "https:" && !url.username && !url.password &&
      !url.hash
    ? url
    : null;
}

type Registration = { id: string; client_id: string; scopes: string[] };
type Completion = (
  token: string,
  tool: ToolConfiguration,
) => Promise<Registration | null>;

export function createDynamicRegistration(
  baseUrl: string,
  issuer: string,
  portalOrigins: string[],
  complete: Completion,
) {
  const base = new URL(baseUrl);
  const identity = new URL(issuer);
  if (
    base.protocol !== "https:" || base.origin !== identity.origin ||
    !base.pathname.startsWith(identity.pathname.replace(/\/$/, "") + "/") ||
    !portalOrigins.includes(base.origin)
  ) return undefined;

  const registrationEndpoint = base.href + "/registration";
  const discoveryEndpoint = base.href + "/registration/configuration";
  const headers = {
    "Cache-Control": "no-store",
    "Referrer-Policy": "no-referrer",
    "X-Content-Type-Options": "nosniff",
  };
  const json = (body: Json, status = 200) =>
    Response.json(body, { status, headers });
  return {
    async begin(
      input: Json,
      origin: string,
      issue: (grant: RegistrationGrant) => Promise<string | null>,
    ) {
      if (origin !== identity.origin) return null;
      let grant: RegistrationGrant | null;
      if (nativeProtocol) {
        // A private key or an unexpected nested value must never reach IPC.
        if (
          !object(input.key) ||
          Object.entries(input.key).some(([field, value]) =>
            !["kty", "kid", "n", "e", "alg", "use"].includes(field) ||
            typeof value !== "string"
          ) || typeof input.course !== "string" ||
          typeof input.initiation !== "string" ||
          typeof input.jwks !== "string" ||
          typeof input.roster !== "boolean" || typeof input.grades !== "boolean"
        ) return null;
        const publicFields = {
          course: input.course,
          initiation: input.initiation,
          jwks: input.jwks,
          key: input.key,
          roster: input.roster,
          grades: input.grades,
        };
        grant = await projectProtocol<RegistrationGrant>("grant", publicFields);
      } else {
        grant = await (await import("./registration-legacy.ts")).normalizeGrant(
          input,
          https,
          uuid,
        );
      }
      if (
        !grant || !uuid.test(grant.course) ||
        typeof grant.roster !== "boolean" ||
        typeof grant.grades !== "boolean" ||
        !object(grant.key)
      ) return null;
      const initiation = https(grant.initiation);
      const jwks = https(grant.jwks);
      if (!initiation || !jwks || initiation.origin !== jwks.origin) {
        return null;
      }
      const key = await crypto.subtle.importKey(
        "jwk",
        grant.key as JsonWebKey,
        { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" },
        false,
        ["verify"],
      );
      const algorithm = key.algorithm as RsaHashedKeyAlgorithm;
      if (algorithm.modulusLength < 2048 || algorithm.modulusLength > 4096) {
        return null;
      }
      const token = await issue(grant);
      if (!token || !/^[a-f0-9]{64}$/.test(token)) return null;
      initiation.searchParams.set("openid_configuration", discoveryEndpoint);
      initiation.searchParams.set("registration_token", token);
      return { redirect: initiation.href };
    },
    async route(request: Request, path: string) {
      if (
        path === "/learning-lti/registration/configuration" &&
        request.method === "GET"
      ) {
        return json({
          issuer,
          authorization_endpoint: new URL("/lti/authorize", identity).href,
          token_endpoint: base.href + "/token",
          jwks_uri: base.href + "/jwks",
          registration_endpoint: registrationEndpoint,
          token_endpoint_auth_methods_supported: ["private_key_jwt"],
          token_endpoint_auth_signing_alg_values_supported: ["RS256"],
          scopes_supported: ["openid", rosterScope, ...agsScopes],
          response_types_supported: ["id_token"],
          grant_types_supported: ["implicit", "client_credentials"],
          id_token_signing_alg_values_supported: ["RS256"],
          claims_supported: ["sub", "iss"],
          subject_types_supported: ["pairwise"],
          [platformConfiguration]: {
            product_family_code: "luminovia-portal",
            version: "1.0",
            messages_supported: [
              { type: "LtiResourceLinkRequest" },
              { type: "LtiDeepLinkingRequest" },
            ],
          },
        });
      }
      if (path !== "/learning-lti/registration" || request.method !== "POST") {
        return null;
      }
      const token = /^Bearer ([a-f0-9]{64})$/i.exec(
        request.headers.get("authorization") ?? "",
      )?.[1];
      if (!token) return json({ error: "invalid_token" }, 401);
      try {
        if (
          request.headers.get("content-type")?.split(";", 1)[0].trim()
            .toLowerCase() !== "application/json"
        ) {
          return json({ error: "invalid_client_metadata" }, 400);
        }
        const metadata = await boundedJson(request, 16_384);
        const tool = nativeProtocol
          ? await projectProtocol<ToolConfiguration>("registration", metadata)
          : (await import("./registration-legacy.ts")).requestedTool(
            metadata,
            toolConfiguration,
            https,
          );
        if (!tool) return json({ error: "invalid_client_metadata" }, 400);
        const confirmed = await complete(token, tool);
        if (!confirmed) return json({ error: "invalid_client_metadata" }, 400);
        return json({
          client_id: confirmed.client_id,
          client_name: tool.title,
          application_type: "web",
          response_types: ["id_token"],
          grant_types: ["implicit", "client_credentials"],
          initiate_login_uri: tool.login,
          redirect_uris: [tool.redirect],
          jwks_uri: tool.jwks,
          token_endpoint_auth_method: "private_key_jwt",
          scope: confirmed.scopes.join(" "),
          [toolConfiguration]: {
            domain: new URL(tool.target).host,
            target_link_uri: tool.target,
            deployment_id: confirmed.id,
            claims: ["iss", "sub"],
            ...(tool.picker
              ? {
                messages: [{
                  type: "LtiDeepLinkingRequest",
                  target_link_uri: tool.picker,
                }],
              }
              : {}),
          },
        }, 201);
      } catch (error) {
        if (error instanceof ProtocolUnavailable) {
          return json({ error: "temporarily_unavailable" }, 503);
        }
        return json(
          { error: "invalid_client_metadata" },
          error instanceof RequestBodyTooLarge ? 413 : 400,
        );
      }
    },
  };
}
