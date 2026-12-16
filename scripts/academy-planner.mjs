/** Compatibility checkout only. Storage-only installations never replay SQL. */
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { join } from "node:path";
import { requireReplayMode } from "./migration-history.mjs";

const checkout = fileURLToPath(new URL("../", import.meta.url));
let planner;
export function academyPlanner() {
  requireReplayMode();
  if (planner) return planner;
  const env = { CARGO_PROFILE_DEV_DEBUG: "0", CARGO_INCREMENTAL: "0", CARGO_BUILD_JOBS: "1" };
  for (const key of ["PATH", "HOME", "CARGO_HOME", "RUSTUP_HOME", "TMPDIR"])
    if (process.env[key]) env[key] = process.env[key];
  const crate = join(checkout, "scripts/revamp/migration-history");
  const target = join(crate, "target");
  const build = spawnSync("cargo", [
    "+1.100.1", "build", "--locked", "--offline", "--quiet",
    "--bin", "migration-history", "--manifest-path", join(crate, "Cargo.toml"),
    "--target-dir", target,
  ], { cwd: checkout, env, timeout: 300000, stdio: "ignore" });
  if (build.status !== 0) throw new Error("academy_migration_planner_required");
  planner = join(target, "debug/migration-history");
  return planner;
}

function execute(args, timeout) {
  const result = spawnSync(academyPlanner(), args, {
    cwd: checkout, env: { PATH: process.env.PATH }, encoding: "utf8",
    timeout, maxBuffer: 4096, stdio: ["ignore", "pipe", "ignore"],
  });
  if (result.status !== 0) throw new Error("academy_migration_database_rejected");
  return JSON.parse(result.stdout);
}

export function academyInventory() {
  return execute(["academy-inventory", checkout], 30000);
}

export function upgradeAcademy(runtime, terms) {
  const expected = academyInventory();
  const receipt = execute([
    "academy-upgrade", checkout, terms.installation_id, terms.edition, runtime,
  ], 600000);
  if (!Number.isSafeInteger(expected.count) || expected.count <= 0 ||
      receipt.migration_count !== expected.count || receipt.last_version !== expected.last_version)
    throw new Error("academy_migration_receipt");
  return receipt;
}
