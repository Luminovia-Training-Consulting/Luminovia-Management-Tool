// Synthetic, isolated candidate environments only.
import { readFileSync } from "node:fs";
import { parseEnv } from "node:util";
import { maintenance } from "../../native-maintenance.mjs";

export function generate(output, options, flags = []) {
  return maintenance([
    "--generate-env",
    "--output",
    output,
    "--portal-origin",
    options.portalOrigin,
    "--api-origin",
    options.apiOrigin,
    "--data-dir",
    options.dataDirectory,
    ...(options.network ? ["--network", options.network] : []),
    ...flags,
  ]);
}

export function createConfiguration(output, options) {
  const flags = [];
  for (const [value, flag] of [
    [options.enableAuthenticator, "--enable-authenticator"],
    [
      options.enableAuthenticatorSecurityNotices,
      "--enable-authenticator-security-notices",
    ],
  ]) {
    if (value !== undefined && typeof value !== "boolean")
      throw new Error("flags must be boolean");
    if (value) flags.push(flag);
  }
  const result = generate(output, options, flags);
  if (result.status !== 0)
    throw result.error ?? new Error(result.stderr || "native setup failed");
  const paths = [output, output + ".public.env", output + ".notification.env"];
  const [server, browser, notification] = paths.map((path) =>
    parseEnv(readFileSync(path, "utf8")),
  );
  return { paths, server, public: browser, notification };
}
