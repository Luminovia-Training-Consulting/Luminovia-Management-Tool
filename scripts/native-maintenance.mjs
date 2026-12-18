import { spawnSync } from "node:child_process";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { buildEnvironment } from "./migration-history.mjs";

const backend = fileURLToPath(new URL("../backend/", import.meta.url));

export function maintenanceBinary() {
  if (process.env.LUMINOVIA_MAINTENANCE_BINARY !== undefined)
    return process.env.LUMINOVIA_MAINTENANCE_BINARY;
  const result = spawnSync(
    "cargo",
    [
      "build",
      "--locked",
      "--offline",
      "--message-format=json",
      "--features",
      "finance-db",
      "--bin",
      "luminovia-maintenance",
    ],
    {
      cwd: backend,
      env: buildEnvironment(),
      encoding: "utf8",
      timeout: 300000,
      maxBuffer: 16 * 1024 * 1024,
      stdio: ["ignore", "pipe", "ignore"],
    },
  );
  if (result.status !== 0) throw new Error("academy_migration_planner_required");
  const artifact = result.stdout
    .trim()
    .split("\n")
    .map((line) => JSON.parse(line))
    .find(
      (row) =>
        row.reason === "compiler-artifact" &&
        row.target?.name === "luminovia-maintenance" &&
        row.executable,
    );
  if (!artifact) throw new Error("academy_migration_planner_required");
  return artifact.executable;
}

// Operators can pin the release binary. Source checkouts use the locked crate.
export function maintenance(args) {
  return invoke(args, false);
}

// Capture only explicitly read-only plans. No runtime.env or signing material.
export function academyPlan(command, facts) {
  if (
    ![
      "--describe-academy-runtime",
      "--plan-academy-staging",
      "--academy-capacity",
      "--academy-host",
      "--academy-target",
      "--academy-rate",
      "--academy-exchange",
      "--academy-ingress",
    ].includes(command)
  )
    throw new Error("academy_plan_invalid");
  const input = JSON.stringify(facts);
  const limit =
    command === "--academy-ingress" || command === "--academy-host"
      ? 2 * 1024 * 1024
      : command === "--academy-rate"
        ? 32768
        : 16384;
  if (!input || Buffer.byteLength(input) > limit)
    throw new Error("academy_plan_invalid");
  const result = invoke([command], true, input);
  if (result.error || result.status !== 0) {
    const reason = result.stderr?.trim().split("\n").at(-1);
    throw new Error(
      /^academy_(runtime|staging|install|database|ingress)_[a-z_]+$/.test(
        reason,
      )
        ? reason
        : "academy_plan_invalid",
    );
  }
  try {
    return JSON.parse(result.stdout);
  } catch {
    throw new Error("academy_plan_invalid");
  }
}

function invoke(args, plan, input) {
  const binary = process.env.LUMINOVIA_MAINTENANCE_BINARY;
  const options = {
    stdio: [input ? "pipe" : "ignore", plan ? "pipe" : "ignore", "pipe"],
    input,
    encoding: "utf8",
    maxBuffer: 1024 * 1024,
  };
  if (binary !== undefined) {
    if (!binary.startsWith("/") || resolve(binary) !== binary)
      throw new Error("invalid maintenance binary path");
    return spawnSync(binary, args, plan ? { ...options, env: {} } : options);
  }
  return spawnSync(
    "cargo",
    [
      "run",
      "--quiet",
      "--locked",
      "--manifest-path",
      join(backend, "Cargo.toml"),
      "--features",
      "finance-db",
      "--bin",
      "luminovia-maintenance",
      "--",
      ...args,
    ],
    { ...options, cwd: backend },
  );
}
