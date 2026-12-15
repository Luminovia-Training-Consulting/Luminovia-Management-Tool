/** Build-time adapter for the offline Rust generator. No operator secrets enter Vite. */
import { spawnSync } from "node:child_process";
import { offlineAcademyOperator } from "./academy-operator-bin.mjs";

export const academyClientPaths = ["api/client.ts", "api/client.py"];

export function academyClientAssets(document) {
  const result = spawnSync(offlineAcademyOperator(), ["--browser-clients"], {
    encoding: "utf8",
    env: {},
    input: JSON.stringify(document),
    maxBuffer: 48 * 1024 * 1024,
    timeout: 60000,
  });
  const invalid = "Invalid Academy client generator response.";
  if (result.error || result.status !== 0) {
    const reason = /^academy_clients_rejected: ([^\r\n]{1,160})\n?$/.exec(
      result.stderr,
    );
    throw new Error(reason?.[1] ?? invalid);
  }
  const sources = JSON.parse(result.stdout);
  if (
    !Array.isArray(sources) ||
    sources.length !== academyClientPaths.length ||
    sources.some((source) => typeof source !== "string" || !source)
  )
    throw new Error(invalid);
  return new Map(academyClientPaths.map((path, i) => [path, sources[i]]));
}
