import { serviceRpc } from "../_shared/service-rpc.ts";
import {
  nativeEnabled,
  nativeUser,
  nativeWorkerEnabled,
} from "../_shared/native.ts";
/** Bind LTI launch HTTP handling to the caller's live Supabase Auth session. */
import {withRequestLogging} from "../_shared/request-logging.ts";
import { createClient } from "npm:@supabase/supabase-js@2.119.0";
import { createLtiAdvantage, type RosterInput } from "./advantage.ts";
import { createLtiDeepLink } from "./deep-link.ts";
import { createDynamicRegistration } from "./dynamic-registration.ts";
import type { ToolRegistration } from "./tool-jwt.ts";
import { createLtiHandler, importSigningKey } from "./handler.ts";

const endpoint = Deno.env.get("SUPABASE_URL") ?? "";
const anon = Deno.env.get("SUPABASE_ANON_KEY") ?? "";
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
const advantage = workerRpc && serviceUrl
  ? createLtiAdvantage(serviceUrl, {
    nativeQuery: nativeRoster,
    normalizeRosterInput: nativeRoster
      ? async (query) => {
        const result = await workerRpc("roster_input", {query});
        if (result.error) throw new Error("roster_input_unavailable");
        return result.data as RosterInput | null;
      }
      : undefined,
    ags: async (deployment, token, action, item, input, query, canonical) => {
      const result = await workerRpc("lti_ags_service", {
        p_deployment: deployment,
        p_token: token,
        p_action: action,
        p_item: item,
        p_input: input,
        ...(canonical === undefined ? {} : { p_canonical: canonical }),
        ...(query === undefined ? {} : { p_query: query, p_page: true }),
      });
      return { data: result.data, code: result.error?.code };
    },
    registration: registrationFor,
    issueToken: async (registration, assertionId, assertionExpiry, scopes) => {
      const result = await workerRpc("lti_issue_service_token", {
        p_deployment: registration.id,
        p_version: registration.version,
        p_assertion_id: assertionId,
        p_assertion_expiry: assertionExpiry,
        p_scopes: scopes,
        ...(nativeRoster ? { p_token_response: true } : {}),
      });
      return result.error ? null : result.data;
    },
    memberships: async (
      deployment,
      token,
      role,
      after,
      limit,
      resourceLink,
    ) => {
      const result = await workerRpc("lti_resource_memberships", {
        p_deployment: deployment,
        p_token: token,
        p_role: role,
        p_after: after,
        p_limit: limit,
        p_link: resourceLink,
        ...(nativeRoster ? { p_page: true } : {}),
      });
      return result.error ? null : result.data ?? false;
    },
  })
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
    const client = createClient(endpoint, anon, {
      auth: { persistSession: false, autoRefreshToken: false },
      global: { headers: { Authorization: authorization } },
    });
    if ((await client.auth.getUser(authorization.slice(7))).error) return null;
    const userRpc=(name:string,args:Record<string,unknown>)=>nativeUser(authorization.slice(7),name,args,()=>client.rpc(name,args));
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
