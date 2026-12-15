import { agsScopes } from "./ags.ts";
import { bounded } from "./tool-jwt.ts";
import type {
  RegistrationGrant,
  ToolConfiguration,
} from "./dynamic-registration.ts";
type Json = Record<string, unknown>;
const object = (value: unknown): value is Json =>
  !!value && typeof value === "object" && !Array.isArray(value);

function validKey(key: Json) {
  return key.kty === "RSA" && bounded(key.kid, 80) &&
    /^[A-Za-z0-9._-]+$/.test(key.kid) &&
    typeof key.n === "string" && /^[A-Za-z0-9_-]{342,683}$/.test(key.n) &&
    typeof key.e === "string" && /^[A-Za-z0-9_-]{2,8}$/.test(key.e) &&
    (key.alg === undefined || key.alg === "RS256") &&
    (key.use === undefined || key.use === "sig") &&
    Object.keys(key).every((name) =>
      ["kty", "kid", "n", "e", "alg", "use"].includes(name)
    );
}

export function normalizeGrant(
  input: unknown,
  https: (value: unknown) => URL | null,
  uuid: RegExp,
): RegistrationGrant | null {
  if (
    !object(input) || typeof input.course !== "string" ||
    !uuid.test(input.course) || typeof input.roster !== "boolean" ||
    typeof input.grades !== "boolean" || !object(input.key) ||
    !validKey(input.key)
  ) return null;
  const initiation = https(input.initiation);
  const jwks = https(input.jwks);
  if (!initiation || !jwks || initiation.origin !== jwks.origin) return null;
  return {
    course: input.course,
    initiation: input.initiation as string,
    jwks: input.jwks as string,
    key: input.key,
    roster: input.roster,
    grades: input.grades,
  };
}
export function requestedTool(
  value: unknown,
  toolConfiguration: string,
  https: (value: unknown) => URL | null,
): ToolConfiguration | null {
  if (!object(value)) return null;
  const extension = value[toolConfiguration];
  if (
    !object(extension) || !bounded(value.client_name, 140) ||
    value.application_type !== "web" ||
    value.token_endpoint_auth_method !== "private_key_jwt" ||
    !Array.isArray(value.response_types) ||
    !value.response_types.includes("id_token") ||
    !Array.isArray(value.grant_types) ||
    !value.grant_types.includes("implicit") ||
    !value.grant_types.includes("client_credentials") ||
    !Array.isArray(value.redirect_uris) || value.redirect_uris.length < 1 ||
    value.redirect_uris.length > 10 ||
    !bounded(value.scope ?? "openid", 2048)
  ) return null;

  const login = https(value.initiate_login_uri);
  const redirect = https(value.redirect_uris[0]);
  const jwks = https(value.jwks_uri);
  const target = https(extension.target_link_uri);
  if (
    !login || !redirect || !target || !jwks || extension.domain !== target.host
  ) return null;
  const messages = extension.messages ?? [];
  if (
    !Array.isArray(messages) || messages.length > 15 ||
    messages.some((message) => !object(message))
  ) return null;
  const pickerMessage = messages.find((message) =>
    message.type === "LtiDeepLinkingRequest"
  );
  const picker = pickerMessage
    ? https(pickerMessage.target_link_uri ?? extension.target_link_uri)
    : null;
  if (pickerMessage && !picker) return null;
  return {
    title: value.client_name,
    login: value.initiate_login_uri as string,
    redirect: value.redirect_uris[0] as string,
    target: extension.target_link_uri as string,
    jwks: value.jwks_uri as string,
    picker: picker
      ? (pickerMessage.target_link_uri ?? extension.target_link_uri) as string
      : null,
    scopes: [
      ...new Set(String(value.scope ?? "").split(/\s+/).filter(Boolean)),
    ],
  };
}

export function registrationResponse(
  tool: ToolConfiguration,
  confirmed: { id: string; client_id: string; scopes: string[] },
  toolConfiguration: string,
) {
  return {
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
  };
}

const platformConfiguration =
  "https://purl.imsglobal.org/spec/lti-platform-configuration";
const rosterScope =
  "https://purl.imsglobal.org/spec/lti-nrps/scope/contextmembership.readonly";

export function discovery(issuer: string, base: URL, identity: URL) {
  return {
    issuer,
    authorization_endpoint: new URL("/lti/authorize", identity).href,
    token_endpoint: base.href + "/token",
    jwks_uri: base.href + "/jwks",
    registration_endpoint: base.href + "/registration",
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
  };
}
