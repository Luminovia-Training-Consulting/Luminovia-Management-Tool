/** Build-time adapter for the offline Rust generator. No operator secrets enter Vite. */
import { spawnSync } from "node:child_process";
import { lstatSync, realpathSync } from "node:fs";
import { isAbsolute } from "node:path";
import { fileURLToPath } from "node:url";

export const academyClientPaths = ["api/client.ts", "api/client.py"] as const;

let sourceOperator: string | undefined;

function requireAcademyOperator(binary: string | undefined): asserts binary is string {
  if (!binary || !isAbsolute(binary) || realpathSync(binary) !== binary) {
    throw new Error("academy_native_operator_required");
  }
  const file = lstatSync(binary);
  if (!file.isFile()) {
    throw new Error("academy_native_operator_required");
  }
  if (process.platform !== "win32") {
    const uid = process.getuid?.();
    if (
      (file.mode & 0o6022) !== 0 ||
      (uid !== undefined && file.uid !== 0 && file.uid !== uid)
    ) {
      throw new Error("academy_native_operator_required");
    }
  }
}

function buildOfflineAcademyBinary(): string {
  const env: Record<string, string> = {
    CARGO_PROFILE_DEV_DEBUG: "0",
    CARGO_INCREMENTAL: "0",
    CARGO_BUILD_JOBS: process.env.CARGO_BUILD_JOBS ?? "3",
  };
  for (const name of ["PATH", "HOME", "CARGO_HOME", "RUSTUP_HOME", "TMPDIR"]) {
    const value = process.env[name];
    if (value !== undefined) env[name] = value;
  }
  const build = spawnSync(
    "cargo",
    [
      "build",
      "--locked",
      "--offline",
      "--message-format=json",
      "--features",
      "finance-db",
      "--bin",
      "luminovia-academy",
    ],
    {
      cwd: fileURLToPath(new URL("../backend/", import.meta.url)),
      env,
      encoding: "utf8",
      maxBuffer: 16 * 1024 * 1024,
      stdio: ["ignore", "pipe", "pipe"],
    },
  );
  if (build.error || build.status !== 0) {
    throw new Error("academy_native_operator_required");
  }
  interface CompilerArtifact {
    reason?: string;
    target?: { name?: string };
    executable?: string;
  }
  const artifact = build.stdout
    .trim()
    .split("\n")
    .filter(Boolean)
    .map((line) => JSON.parse(line) as CompilerArtifact)
    .find(
      (row) =>
        row.reason === "compiler-artifact" &&
        row.target?.name === "luminovia-academy" &&
        typeof row.executable === "string",
    );
  requireAcademyOperator(artifact?.executable);
  return artifact.executable;
}

function offlineAcademyOperator(): string {
  const configured = process.env.PORTAL_ACADEMY_OPERATOR_BIN;
  const mode = process.env.PORTAL_RUST_STORAGE_ONLY ?? "0";
  if (mode !== "0" && mode !== "1") {
    throw new Error("academy_native_operator_required");
  }
  if (configured !== undefined || mode === "1") {
    requireAcademyOperator(configured);
    return configured;
  }
  sourceOperator ??= buildOfflineAcademyBinary();
  requireAcademyOperator(sourceOperator);
  return sourceOperator;
}

export function academyClientAssets(document: unknown): Map<string, string> {
  const result = spawnSync(offlineAcademyOperator(), ["--browser-clients"], {
    encoding: "utf8",
    env: {},
    input: JSON.stringify(document),
    maxBuffer: 48 * 1024 * 1024,
    timeout: 60000,
  });
  const invalid = "Invalid Academy client generator response.";
  if (result.error || result.status !== 0) {
    const reason = /^academy_clients_rejected: ([^\r\n]{1,160})\r?\n?$/.exec(
      result.stderr ?? "",
    );
    throw new Error(reason?.[1] ?? invalid);
  }
  const sources: unknown = JSON.parse(result.stdout);
  if (
    !Array.isArray(sources) ||
    sources.length !== academyClientPaths.length ||
    !sources.every((source): source is string => typeof source === "string" && source.length > 0)
  ) {
    throw new Error(invalid);
  }
  return new Map(academyClientPaths.map((path, i) => [path, sources[i]]));
}
