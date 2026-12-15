/** Only public file bytes enter the offline operator. No keys or host paths. */
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { offlineAcademyOperator } from "./academy-licence.mjs";

export function inventory(files) {
  return [...files.keys()].sort().map((path) => {
    const bytes = files.get(path);
    return {
      path,
      sha256: createHash("sha256").update(bytes).digest("hex"),
      bytes: bytes.length,
    };
  });
}

export function browserArchive(mode, metadata, contract, records, data) {
  const {
    sourceRevision,
    edition,
    installationId,
    name,
    shortName,
    defaultLanguage,
    themeColor,
  } = metadata;
  const brand = {
    sourceRevision,
    edition,
    installationId,
    name,
    shortName,
    defaultLanguage,
    themeColor,
  };
  const header = Buffer.from(
    JSON.stringify({ brand, contract, files: records }) + "\n",
  );
  const parts = records ? records.map(({ path }) => data.get(path)) : [data];
  if (
    header.length > 8 * 1024 * 1024 ||
    parts.reduce((n, part) => n + part.length, 0) > 65 * 1024 * 1024
  )
    throw new Error("Customer browser archive exceeds its byte budget.");
  const writing = mode === "--browser-pack";
  const result = spawnSync(offlineAcademyOperator(), [mode], {
    input: Buffer.concat([header, ...parts]),
    env: {},
    timeout: 60000,
    maxBuffer: writing ? 65 * 1024 * 1024 : 1024 * 1024,
  });
  if (result.error || result.status !== 0 || !result.stdout?.length) {
    const reason = /^academy_archive_rejected: ([^\r\n]{1,160})\n?$/.exec(
      result.stderr?.toString(),
    );
    throw new Error(
      reason?.[1] ??
        (writing
          ? "Cannot create customer browser archive."
          : "Unexpected entry in customer browser archive."),
    );
  }
  return result.stdout;
}
export function validateAcademyBrowserInventory(
  files,
  sourceRevision,
  edition,
) {
  const response = browserArchive(
    "--browser-sbom",
    { sourceRevision, edition },
    undefined,
    inventory(files),
    files,
  );
  if (response.toString() !== "ok")
    throw new Error("Invalid Academy inventory response.");
}
