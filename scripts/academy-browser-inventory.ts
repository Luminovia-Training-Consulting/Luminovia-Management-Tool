/** Build a file-bound browser SBOM from the modules rendered into the Academy. */
import { spawnSync } from "node:child_process";
import { isAbsolute } from "node:path";
import { offlineAcademyOperator } from "./academy-operator-bin.mjs";

export const academySbomPath = "api/browser-sbom.cdx.json";
export const academyNoticesPath = "api/dependency-licenses.txt";

export { recordAcademyBrowserModules } from "./academy-browser-trace.ts";
export { validateAcademyBrowserInventory } from "./academy-browser-operator.mjs";

/** Generate the dependency inventory entirely in the offline native operator. */
export function writeAcademyBrowserInventory({
  dist,
  tracePath,
  modules,
  packageLock,
  revision,
  edition,
}: {
  dist: string;
  tracePath: string;
  modules: string;
  packageLock: string;
  revision: string;
  edition: "customer-managed" | "customer-self-hosted";
}) {
  if (![dist, tracePath, modules, packageLock].every(isAbsolute))
    throw new Error("academy_inventory_rejected: absolute paths required");
  const result = spawnSync(offlineAcademyOperator(), ["--browser-inventory"], {
    env: {},
    input: JSON.stringify({
      dist,
      tracePath,
      modules,
      packageLock,
      revision,
      edition,
    }),
    encoding: "utf8",
    timeout: 60_000,
    maxBuffer: 1024,
    stdio: ["pipe", "pipe", "pipe"],
  });
  if (!result.error && result.status === 0 && result.stdout === "ok\n") return;
  const reason = /^academy_inventory_rejected: ([^\r\n]{1,160})\n?$/.exec(
    result.stderr ?? "",
  )?.[1];
  throw new Error(reason ?? "academy_inventory_rejected");
}
