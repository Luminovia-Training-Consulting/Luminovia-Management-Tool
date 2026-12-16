import { spawnSync } from "node:child_process";
import { lstatSync, realpathSync } from "node:fs";
import { isAbsolute } from "node:path";
import { fileURLToPath } from "node:url";

// Operator installs pin the binary. Only a source checkout in compatibility
// mode may build from the locked crate. Never pass the calling environment,
// operator inputs or vendor key material to Cargo.
let sourceOperator;
export function offlineAcademyOperator() {
  const configured = process.env.PORTAL_ACADEMY_OPERATOR_BIN;
  const mode = process.env.PORTAL_RUST_STORAGE_ONLY ?? "0";
  if (mode !== "0" && mode !== "1")
    throw new Error("academy_native_operator_required");
  if (configured !== undefined || mode === "1") {
    requireAcademyOperator(configured);
    return configured;
  }
  sourceOperator ??= buildOfflineRustTool("--bin", "luminovia-academy");
  requireAcademyOperator(sourceOperator);
  return sourceOperator;
}

export function buildOfflineRustTool(kind, name) {
  if (
    !["--bin", "--example"].includes(kind) ||
    !/^[a-z][a-z0-9_-]+$/.test(name)
  )
    throw new Error("academy_native_operator_required");
  const env = {
    CARGO_PROFILE_DEV_DEBUG: "0",
    CARGO_INCREMENTAL: "0",
    CARGO_BUILD_JOBS: process.env.CARGO_BUILD_JOBS ?? "3",
  };
  for (const name of ["PATH", "HOME", "CARGO_HOME", "RUSTUP_HOME", "TMPDIR"])
    if (process.env[name] !== undefined) env[name] = process.env[name];
  const build = spawnSync(
    "cargo",
    [
      "build",
      "--locked",
      "--offline",
      "--message-format=json",
      "--features",
      "finance-db",
      kind,
      name,
    ],
    {
      cwd: fileURLToPath(new URL("../backend/", import.meta.url)),
      env,
      encoding: "utf8",
      maxBuffer: 16 * 1024 * 1024,
      stdio: ["ignore", "pipe", "pipe"],
    },
  );
  if (build.error || build.status !== 0)
    throw new Error("academy_native_operator_required");
  const artifact = build.stdout
    .trim()
    .split("\n")
    .map((line) => JSON.parse(line))
    .find(
      (row) =>
        row.reason === "compiler-artifact" &&
        row.target?.name === name &&
        row.executable,
    );
  requireAcademyOperator(artifact?.executable);
  return artifact.executable;
}

export function requireAcademyOperator(binary) {
  if (!isAbsolute(binary ?? "") || realpathSync(binary) !== binary)
    throw new Error("academy_native_operator_required");
  const file = lstatSync(binary);
  if (
    !file.isFile() ||
    (file.mode & 0o6022) !== 0 ||
    ![0, process.getuid()].includes(file.uid)
  )
    throw new Error("academy_native_operator_required");
}
