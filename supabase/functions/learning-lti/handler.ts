import { storageOnly } from "../_shared/native.ts";
import {
  nativeProtocol,
  projectProtocol,
  ProtocolUnavailable,
} from "./protocol.ts";
/** OIDC resource-link message boundary for a locally registered LTI 1.3 tool. */
import type { serviceClaims } from "./service-claims.ts";
import type { createLtiDeepLink } from "./deep-link.ts";
import type {
  createDynamicRegistration,
  RegistrationGrant,
} from "./dynamic-registration.ts";
import { boundedJson, RequestBodyTooLarge } from "../_shared/bounded-body.ts";
export interface LaunchHint {
  id: string;
  client_id: string;
  login_uri: string;
  target_uri: string;
  login_hint: string;
  message_hint: string;
}

export interface AuthorizedLaunch {
  token_claims?: { iat: number; exp: number; jti: string };
  message_claims?: Record<string, unknown>;
  id: string;
  subject: string;
  client_id: string;
  context_id: string;
  target_uri: string;
  redirect_uri: string;
  role: "Instructor" | "Learner";
  nrps_enabled?: boolean;
  deep_link_data?: string;
  deep_link_settings?: Record<string, unknown>;
  resource_link_id?: string;
  resource_custom?: Record<string, string>;
  ags_enabled?: boolean;
  ags_lineitem?: string;
  registration_scopes?: string[];
}

export type ProtocolRequest = {
  client_id: string;
  redirect_uri: string;
  login_hint: string;
  lti_message_hint: string;
  nonce: string;
  state: string;
};

type Principal = {
  register?: (grant: RegistrationGrant) => Promise<string | null>;
  prepare: (
    id: string,
    proof: string,
    placement?: { resource?: string; portalOrigin?: string },
  ) => Promise<LaunchHint | null>;
  consume: (
    request: ProtocolRequest,
    proof: string,
  ) => Promise<AuthorizedLaunch | null>;
};

type SigningKey = {
  issuer: string;
  publicKey: JsonWebKey & { kid: string };
  key: CryptoKey;
};

const uuid = /^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$/i;
const keyId = /^[A-Za-z0-9._-]{1,80}$/;
const claim = "https://purl.imsglobal.org/spec/lti/claim/";
const utf8 = new TextEncoder();
/** Parse registered tool addresses without normalization or network requests. */
export function httpsUrl(value: string): URL {
  const result = new URL(value);
  if (
    !value.startsWith("https://") || result.protocol !== "https:" ||
    result.username || result.password || result.hash ||
    value.length > 1500 || /[\s\\]/.test(value)
  ) throw new Error("invalid_lti_uri");
  return result;
}

/** Import the operator-provided key and construct a public JWK projection explicitly. */
export async function importSigningKey(
  issuer: string,
  raw: string,
): Promise<SigningKey> {
  const identity = httpsUrl(issuer);
  if (identity.search || issuer.includes("?")) {
    throw new Error("invalid_lti_issuer");
  }
  const jwk = JSON.parse(raw) as JsonWebKey & { kid?: string };
  if (
    jwk.kty !== "RSA" || !jwk.kid || !keyId.test(jwk.kid) || !jwk.n || !jwk.e ||
    !jwk.d ||
    (jwk.alg && jwk.alg !== "RS256")
  ) throw new Error("invalid_lti_key");
  const key = await crypto.subtle.importKey(
    "jwk",
    jwk,
    { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const mechanism = key.algorithm as RsaHashedKeyAlgorithm;
  if (mechanism.modulusLength < 2048 || mechanism.modulusLength > 4096) {
    throw new Error("invalid_lti_key");
  }
  return {
    issuer,
    key,
    publicKey: {
      kty: "RSA",
      kid: jwk.kid,
      n: jwk.n,
      e: jwk.e,
      use: "sig",
      alg: "RS256",
    },
  };
}

const base64url = (bytes: Uint8Array) =>
  btoa(String.fromCharCode(...bytes))
    .replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");

/** Include only the pseudonymous, course-specific claims required for a resource launch. */
async function signLaunch(
  signing: SigningKey,
  launch: AuthorizedLaunch,
  nonce: string,
  services: object,
) {
  if (storageOnly && !launch.message_claims) throw new ProtocolUnavailable();
  const messageClaims = launch.message_claims
    ? Object.fromEntries(Object.entries(launch.message_claims).map(
      ([name, value]) => [claim + name, value],
    ))
    : (await import("./message-legacy.ts")).messageClaims(launch);
  const token = launch.token_claims ?? (storageOnly
    ? null
    : (await import("./message-legacy.ts")).tokenClaims());
  if (
    !token || !Number.isSafeInteger(token.iat) || !Number.isSafeInteger(token.exp) ||
    token.exp - token.iat !== 120 || typeof token.jti !== "string" ||
    !uuid.test(token.jti) || token.exp <= Math.floor(Date.now() / 1000)
  ) throw new ProtocolUnavailable();
  const header = { alg: "RS256", typ: "JWT", kid: signing.publicKey.kid };
  const payload = {
    iss: signing.issuer,
    sub: launch.subject,
    aud: launch.client_id,
    iat: token.iat,
    exp: token.exp,
    jti: token.jti,
    nonce,
    ...services,
    ...messageClaims,
  };
  const message = [header, payload].map((part) =>
    base64url(utf8.encode(JSON.stringify(part)))
  ).join(".");
  const signature = await crypto.subtle.sign(
    signing.key.algorithm,
    signing.key,
    utf8.encode(message),
  );
  return message + "." + base64url(new Uint8Array(signature));
}

/** Validate exact OIDC mode and caller-supplied values before touching the one-time transaction. */
/** The JWKS is public; both browser actions require an authenticated portal bearer and exact origin. */
export function createLtiHandler(options: {
  origins: string[];
  signing: SigningKey | null;
  advantage?: ReturnType<typeof serviceClaims> & {
    route: (request: Request, path: string) => Promise<Response | null>;
  };
  deepLink?: ReturnType<typeof createLtiDeepLink>;
  dynamicRegistration?: ReturnType<typeof createDynamicRegistration>;
  principal: (bearer: string) => Promise<Principal | null>;
}) {
  return async (request: Request) => {
    const origin = request.headers.get("origin") ?? "";
    const allowed = options.origins.includes(origin);
    const headers = new Headers({
      "Cache-Control": "no-store",
      "Referrer-Policy": "no-referrer",
      "X-Content-Type-Options": "nosniff",
    });
    if (allowed) {
      headers.set("Access-Control-Allow-Origin", origin);
      headers.set("Vary", "Origin");
    }
    const json = (status: number, value: object) =>
      new Response(JSON.stringify(value), {
        status,
        headers: new Headers([...headers, [
          "Content-Type",
          "application/json",
        ]]),
      });
    const path = new URL(request.url).pathname.replace(
      /^\/functions\/v1(?=\/)/,
      "",
    );
    if (request.method === "GET" && path === "/learning-lti/jwks") {
      return options.signing
        ? json(200, { keys: [options.signing.publicKey] })
        : json(503, { error: "lti_unconfigured" });
    }
    if (
      path === "/learning-lti/deep-link-return" && request.method === "POST" &&
      options.deepLink
    ) {
      return await options.deepLink.receive(request);
    }
    const registrationResponse = await options.dynamicRegistration?.route(
      request,
      path,
    );
    if (registrationResponse) return registrationResponse;
    const service = await options.advantage?.route(request, path);
    if (service) return service;
    if (!allowed) return json(403, { error: "lti_origin" });
    if (request.method === "OPTIONS") {
      headers.set("Access-Control-Allow-Methods", "POST, OPTIONS");
      headers.set(
        "Access-Control-Allow-Headers",
        "authorization, apikey, content-type, x-client-info",
      );
      return new Response(null, { status: 204, headers });
    }
    if (request.method !== "POST" || path !== "/learning-lti") {
      return json(405, { error: "lti_method" });
    }
    if (!options.signing) return json(503, { error: "lti_unconfigured" });
    // Browser actions use a small JSON envelope; raw protocol forms and uploads are not accepted here.
    if (!request.headers.get("content-type")?.startsWith("application/json")) {
      return json(400, { error: "lti_body" });
    }
    const bearer = request.headers.get("authorization");
    if (!bearer || !/^Bearer [A-Za-z0-9._-]+$/.test(bearer)) {
      return json(401, { error: "lti_session" });
    }

    try {
      const input = await boundedJson(request, 8192);
      if (!input || typeof input !== "object" || Array.isArray(input)) {
        return json(400, { error: "lti_body" });
      }
      const body = input as Record<string, unknown>;
      const principal = await options.principal(bearer);
      if (!principal) return json(401, { error: "lti_session" });
      if (body.action === "register") {
        if (!principal.register || !options.dynamicRegistration) {
          return json(503, { error: "lti_registration_unconfigured" });
        }
        const begun = await options.dynamicRegistration.begin(
          body,
          origin,
          principal.register,
        );
        return begun
          ? json(200, begun)
          : json(403, { error: "lti_registration_grant" });
      }
      if (typeof body.proof !== "string" || !uuid.test(body.proof)) {
        return json(400, { error: "lti_body" });
      }
      if (
        body.action === "prepare" && typeof body.registration === "string" &&
        uuid.test(body.registration)
      ) {
        if (body.mode !== undefined && body.mode !== "select") {
          return json(400, { error: "lti_prepare" });
        }
        if (
          body.mode === "select" &&
          (!options.deepLink || body.resource !== undefined)
        ) {
          return json(403, { error: "lti_prepare" });
        }
        if (
          body.resource !== undefined &&
          (typeof body.resource !== "string" || !uuid.test(body.resource))
        ) {
          return json(400, { error: "lti_prepare" });
        }
        const prepared = await principal.prepare(
          body.registration,
          body.proof,
          {
            resource: body.resource,
            portalOrigin: body.mode === "select" ? origin : undefined,
          },
        );
        if (!prepared) return json(403, { error: "lti_prepare" });
        const login = httpsUrl(prepared.login_uri);
        httpsUrl(prepared.target_uri);
        for (
          const [name, value] of Object.entries({
            iss: options.signing.issuer,
            client_id: prepared.client_id,
            lti_deployment_id: prepared.id,
            login_hint: prepared.login_hint,
            lti_message_hint: prepared.message_hint,
            target_link_uri: prepared.target_uri,
          })
        ) login.searchParams.set(name, value);
        return json(200, {
          redirect: login.href,
          login_hint: prepared.login_hint,
        });
      }
      if (body.action !== "authorize") {
        return json(400, { error: "lti_action" });
      }
      const protocol = nativeProtocol
        ? await projectProtocol<ProtocolRequest>("authorization", body)
        : (await import("./authorization-legacy.ts")).authorization(
          body,
          httpsUrl,
        );
      if (!protocol) return json(400, { error: "lti_authorization" });
      const launch = await principal.consume(protocol, body.proof);
      if (
        !launch || launch.client_id !== protocol.client_id ||
        launch.redirect_uri !== protocol.redirect_uri
      ) {
        return json(403, { error: "lti_launch" });
      }
      httpsUrl(launch.target_uri);
      if (launch.deep_link_data && !options.deepLink) {
        return json(403, { error: "lti_launch" });
      }
      const claims = launch.deep_link_data
        ? options.deepLink!.settings(
          launch.deep_link_data,
          launch.ags_enabled === true,
          launch.deep_link_settings,
        )
        : options.advantage?.claims(launch) ?? {};
      return json(200, {
        redirect: launch.redirect_uri,
        state: protocol.state,
        id_token: await signLaunch(
          options.signing,
          launch,
          protocol.nonce,
          claims,
        ),
      });
    } catch (error) {
      if (error instanceof ProtocolUnavailable) {
        return json(503, { error: "temporarily_unavailable" });
      }
      return json(error instanceof RequestBodyTooLarge ? 413 : 400, {
        error: "lti_request",
      });
    }
  };
}
