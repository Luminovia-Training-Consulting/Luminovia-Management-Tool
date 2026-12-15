/** Generate only compatibility adapters. Rust embeds the reviewed JSON directly. */
import accounts from "../../backend/src/contracts/accounts.json" with { type: "json" };
import portal from "../../backend/src/contracts/portal.json" with { type: "json" };
const {
  portalHttpActions,
  portalHttpMethods,
  portalHttpPutTargets,
  portalHttpPutVersions,
} = portal;
import {writeFileSync} from "node:fs";
import {pathToFileURL} from "node:url";

const root = new URL("../../", import.meta.url);
// Standalone Edge deployments cannot read files outside their own tree.
// Emit passive compatibility tables instead of rebuilding schemas in Deno.
export function compatibilityContracts() {
  const header = "// Generated from backend/src/contracts by scripts/revamp/generate-portal-registry.mjs.\n";
  return new Map([
    ["supabase/functions/accounts/openapi.ts", header + `export const accountOpenApi = ${JSON.stringify(accounts)};\n`],
    ["supabase/functions/_shared/portal-http-methods.ts", header + `export type PortalHttpMethod = "GET" | "PUT" | "PATCH" | "DELETE";
export type PortalHttpAction = {
  argument: string;
  values: readonly (string | boolean)[];
  target?: string;
  version?: string;
};

type PortalHttpWriteMethod = Exclude<PortalHttpMethod, "GET">;
export const portalHttpMethods: Readonly<Record<string, PortalHttpMethod>> = ${JSON.stringify(portalHttpMethods)};
export const portalHttpPutTargets: Readonly<Record<string, string>> = ${JSON.stringify(portalHttpPutTargets)};
export const portalHttpPutVersions: Readonly<Record<string, string>> = ${JSON.stringify(portalHttpPutVersions)};
export const portalHttpActions: Readonly<Record<string, Partial<Record<PortalHttpWriteMethod, PortalHttpAction>>>> = ${JSON.stringify(portalHttpActions)};
`],
  ]);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  for (const [path, data] of compatibilityContracts()) {
    writeFileSync(new URL(path, root), data);
  }
}
