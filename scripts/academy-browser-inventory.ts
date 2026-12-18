/** Build a file-bound browser SBOM from the modules rendered into the Academy. */
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { isAbsolute } from "node:path";
import { offlineAcademyOperator } from "./academy-operator-bin.mjs";

export const academySbomPath = "api/browser-sbom.cdx.json";
export const academyNoticesPath = "api/dependency-licenses.txt";

export { recordAcademyBrowserModules } from "./academy-browser-trace.ts";

/** Verify a shipped browser file map against the offline Rust SBOM policy. */
export function validateAcademyBrowserInventory(
  files: Map<string, Uint8Array>,
  sourceRevision: string,
  edition: "customer-managed" | "customer-self-hosted",
) {
  const records = [...files.keys()].sort().map((path) => {
    const bytes = files.get(path)!;
    return {
      path,
      sha256: createHash("sha256").update(bytes).digest("hex"),
      bytes: bytes.length,
    };
  });
  const header = Buffer.from(
    JSON.stringify({
      brand: { sourceRevision, edition },
      contract: undefined,
      files: records,
    }) + "\n",
  );
  const parts = records.map(({ path }) => files.get(path)!);
  if (
    header.length > 8 * 1024 * 1024 ||
    parts.reduce((n, part) => n + part.length, 0) > 65 * 1024 * 1024
  )
    throw new Error("Customer browser archive exceeds its byte budget.");
  const result = spawnSync(offlineAcademyOperator(), ["--browser-sbom"], {
    input: Buffer.concat([header, ...parts]),
    env: {},
    timeout: 60000,
    maxBuffer: 1024 * 1024,
  });
  if (result.error || result.status !== 0 || !result.stdout?.length) {
    const reason = /^academy_archive_rejected: ([^\r\n]{1,160})\n?$/.exec(
      result.stderr?.toString(),
    );
    throw new Error(
      reason?.[1] ?? "Unexpected entry in customer browser archive.",
    );
  }
  if (result.stdout.toString() !== "ok")
    throw new Error("Invalid Academy inventory response.");
}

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
