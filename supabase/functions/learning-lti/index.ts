import { serviceRpc } from "../_shared/service-rpc.ts";
import {
  nativeEnabled,
  nativePortalActor,
  storageOnly,
  nativeUser,
  nativeWorkerEnabled,
} from "../_shared/native.ts";
/** Bind LTI launch HTTP handling to the caller's live Supabase Auth session. */
import {withRequestLogging} from "../_shared/request-logging.ts";
import { serviceClaims } from "./service-claims.ts";
import { createLtiDeepLink } from "./deep-link.ts";
import { createDynamicRegistration } from "./dynamic-registration.ts";
import type { ToolRegistration } from "./tool-jwt.ts";
import { createLtiHandler, importSigningKey } from "./handler.ts";

const origins = (Deno.env.get("PORTAL_ALLOWED_ORIGINS") ?? "")
  .split(",").map((origin) => origin.trim()).filter(Boolean);
const signing = await importSigningKey(
  Deno.env.get("LTI_PLATFORM_ISSUER") ?? "",
  Deno.env.get("LTI_PLATFORM_RSA_PRIVATE_JWK") ?? "",
).catch(() => null);

const serviceUrl = Deno.env.get("LTI_PLATFORM_SERVICE_URL");
const workerRpc = signing && serviceUrl ? serviceRpc("launch") : null;
const nativeRoster = nativeWorkerEnabled("launch");
const nativeLaunch = nativeEnabled("PORTAL_RUST_EDGE_USERS");
const requestServiceClaims = !!serviceUrl && !!signing && nativeLaunch;
const registrationFor = async (
  client: string,
  deployment: string | null,
): Promise<ToolRegistration | null> => {
  if (!workerRpc) return null;
  const result = await workerRpc("lti_service_registration", {
    p_client_id: client,
    p_deployment: deployment,
  });
  return result?.error ? null : result?.data ?? null;
};
const ingress = Deno.env.get("PORTAL_RUST_LTI_INGRESS") ?? "0";
if (
  ingress !== "0" &&
  (ingress !== "1" || !storageOnly || !nativeRoster || !requestServiceClaims)
) {
  throw new Error("invalid_lti_ingress");
}
const advantage = workerRpc && serviceUrl
  ? ingress === "1"
    ? { ...serviceClaims(serviceUrl, true), route: async () => null }
    : (await import("./advantage-edge.ts")).edgeAdvantage(
      serviceUrl, workerRpc, nativeRoster, registrationFor,
    )
  : undefined;

const deepLink = workerRpc && serviceUrl && signing
  ? createLtiDeepLink(serviceUrl, signing.issuer, origins, {
    registration: registrationFor,
    receive: async (registration, data, item) => {
      const result = await workerRpc("receive_lti_deep_link", {
        p_deployment: registration.id,
        p_version: registration.version,
        p_data: data,
        p_item: item,
      });
      return result.error ? null : result.data;
    },
  })
  : undefined;

const dynamicRegistration = workerRpc && serviceUrl && signing
  ? createDynamicRegistration(
    serviceUrl,
    signing.issuer,
    origins,
    async (token, tool) => {
      const result = await workerRpc("lti_complete_dynamic_registration", {
        p_token: token,
        p_input: tool,
        ...(nativeRoster ? { p_response: true } : {}),
      });
      return result.error ? null : result.data;
    },
  )
  : undefined;

Deno.serve(withRequestLogging("learning-lti", createLtiHandler({
  origins,
  signing,
  advantage,
  deepLink,
  dynamicRegistration,
  principal: async (authorization) => {
    const token = authorization.slice(7);
    const client = storageOnly ? null :
      await (await import("../_shared/rpc-client-legacy.ts")).authenticatedClient(authorization);
    if (storageOnly ? !(await nativePortalActor(token)) : !client) return null;
    const userRpc = (name: string, args: Record<string, unknown>) =>
      nativeUser(token, name, args, () => {
        if (!client) throw new Error("native session required");
        return client.rpc(name, args);
      });
    return {
      register: async (grant) => {
        const result = await userRpc("lti_begin_dynamic_registration", {
          p_run_id: grant.course,
          p_initiation_uri: grant.initiation,
          p_jwks_uri: grant.jwks,
          p_tool_key: grant.key,
          p_roster: grant.roster,
          p_grades: grant.grades,
        });
        return result.error ? null : result.data;
      },
      prepare: async (id, proof, placement) => {
        const args = { p_registration_id: id, p_browser_proof: proof };
        const result = placement?.portalOrigin || placement?.resource
          ? await userRpc("prepare_lti_placement", {
            ...args,
            p_resource_link_id: placement.resource ?? null,
            p_portal_origin: placement.portalOrigin ?? null,
          })
          : await userRpc("prepare_lti_launch", args);
        return result.error ? null : result.data;
      },
      consume: async (request, proof) => {
        const result = await userRpc("consume_lti_launch", {
          p_login_hint: request.login_hint,
          p_message_hint: request.lti_message_hint,
          p_browser_proof: proof,
          p_client_id: request.client_id,
          p_redirect_uri: request.redirect_uri,
          p_nonce: request.nonce,
          p_state: request.state,
          ...(nativeLaunch ? { p_message_claims: true } : {}),
          ...(requestServiceClaims ? { p_service_claims: true } : {}),
        });
        if (result.error || result.data == null) return null;
        if (nativeLaunch) {
          const claims = result.data.message_claims;
          if (!claims || claims.deployment_id !== result.data.id ||
              claims.target_link_uri !== result.data.target_uri ||
              claims.version !== "1.3.0" || !claims.roles?.length ||
              claims.context?.id !== result.data.context_id) return null;
        }
        if (requestServiceClaims) {
          const claims = result.data.service_claims;
          if (
            !claims || typeof claims !== "object" ||
            typeof claims.roster !== "boolean"
          ) return null;
        }
        return result.data;
      },
    };
  },
})));
