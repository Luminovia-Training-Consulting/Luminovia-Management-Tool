import {
  type AdvantageBackend,
  createLtiAdvantage,
  type RosterInput,
} from "./advantage.ts";
import type { serviceRpc } from "../_shared/service-rpc.ts";

export function edgeAdvantage(
  serviceUrl: string,
  workerRpc: NonNullable<ReturnType<typeof serviceRpc>>,
  nativeRoster: boolean,
  registrationFor: AdvantageBackend["registration"],
) {
  return createLtiAdvantage(serviceUrl, {
    nativeQuery: nativeRoster,
    normalizeRosterInput: nativeRoster
      ? async (query) => {
        const result = await workerRpc("roster_input", { query });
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
  });
}
