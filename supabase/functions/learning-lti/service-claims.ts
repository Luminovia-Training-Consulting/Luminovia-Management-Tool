/** Validate the worker projection before embedding service URLs in a signed launch. */
import { storageOnly } from "../_shared/native.ts";

const legacyGrant = storageOnly
  ? undefined
  : (await import("./ags-legacy.ts")).legacyGrant;

const prefix = "https://purl.imsglobal.org/spec/lti-ags/scope/";
export const agsScopes = [
  prefix + "lineitem",
  prefix + "lineitem.readonly",
  prefix + "result.readonly",
  prefix + "score",
];

export const nrpsScope =
  "https://purl.imsglobal.org/spec/lti-nrps/scope/contextmembership.readonly";

export function serviceClaims(base: string, includeGrades: boolean) {
  const endpoint = new URL(base);
  if (
    endpoint.protocol !== "https:" || endpoint.username || endpoint.password ||
    endpoint.search || endpoint.hash ||
    !endpoint.pathname.endsWith("/functions/v1/learning-lti")
  ) {
    throw new Error("invalid_lti_service_url");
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
        ...(includeGrades && ags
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
  };
}
