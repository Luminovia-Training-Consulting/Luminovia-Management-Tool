/** Compatibility checkout only. Storage-only installations never replay SQL. */
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { join } from "node:path";
import { buildEnvironment, migrationPlanner, requireReplayMode } from "./migration-history.mjs";

const checkout = fileURLToPath(new URL("../", import.meta.url));
export function academyPlanner() {
  requireReplayMode();
  return migrationPlanner();
}

function execute(args, timeout, env = {}) {
  const result = spawnSync(academyPlanner(), args, {
    cwd: checkout, env: { PATH: process.env.PATH, ...env }, encoding: "utf8",
    timeout, maxBuffer: 4096, stdio: ["ignore", "pipe", "ignore"],
  });
  if (result.status !== 0) throw new Error("academy_migration_database_rejected");
  return JSON.parse(result.stdout);
}

export function academyInventory() {
  return execute(["academy-inventory", checkout], 30000);
}

// Compatibility launcher for installations which still use the Node command.
// The native entry also authenticates the release and runtime independently.
export function maintenanceBinary() {
  if (process.env.LUMINOVIA_MAINTENANCE_BINARY !== undefined)
    return process.env.LUMINOVIA_MAINTENANCE_BINARY;
  const env = buildEnvironment();
  const result = spawnSync("cargo", [
    "build", "--locked", "--offline", "--message-format=json",
    "--features", "finance-db", "--bin", "luminovia-maintenance",
  ], {
    cwd: join(checkout, "backend"), env, encoding: "utf8", timeout: 300000,
    maxBuffer: 16 * 1024 * 1024, stdio: ["ignore", "pipe", "ignore"],
  });
  if (result.status !== 0) throw new Error("academy_migration_planner_required");
  const artifact = result.stdout.trim().split("\n").map(line => JSON.parse(line))
    .find(row => row.reason === "compiler-artifact" && row.target?.name === "luminovia-maintenance" && row.executable);
  if (!artifact) throw new Error("academy_migration_planner_required");
  return artifact.executable;
}

export function upgradeAcademy(runtime, terms, licence, key, operator) {
  if (process.env.PGSERVICE || (process.env.PGHOST && process.env.PGDATABASE))
    throw new Error("academy_database_connection_required");
  return execute([
    "academy-upgrade", checkout, terms.installation_id, terms.edition, runtime,
    terms.release_commit, licence, key,
  ], 600000, {
    PORTAL_ACADEMY_OPERATOR_BIN: operator,
    LUMINOVIA_MAINTENANCE_BINARY: maintenanceBinary(),
  });
}
