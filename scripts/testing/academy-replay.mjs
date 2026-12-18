/** Run only the Academy fixture planner against a testDatabase-owned target. */
import { spawn } from "node:child_process";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { migrationPlanner, requireReplayMode } from "../migration-history.mjs";
import { collectUtf8 } from "./utf8-stream.mjs";

function runPlanner(args) {
  requireReplayMode();
  return new Promise((resolve, reject) => {
    const child = spawn(migrationPlanner(), args, {
      env: { PATH: process.env.PATH },
      stdio: ["ignore", "pipe", "pipe"],
      timeout: 600_000,
      killSignal: "SIGKILL",
    });
    const stdout = collectUtf8(child.stdout);
    const stderr = collectUtf8(child.stderr);
    child.once("error", () => reject(new Error("academy_fixture_spawn")));
    child.once("close", (code) => {
      if (code === 0) resolve(stdout().trim());
      else reject(new Error(stderr().trim() || "academy_fixture_failed"));
    });
  });
}

export async function runAcademyFixture({
  installationId, edition, migrations, container, database,
}) {
  if (
    typeof container !== "string" ||
    container !== (process.env.PORTAL_DB_CONTAINER ?? "supabase_db_luminovia-portal") ||
    !/^supabase_db_luminovia-portal(?:-test(?:-[a-zA-Z0-9_-]+)?)?$/.test(container) ||
    typeof database !== "string" ||
    !/^academy_(?:migration|upgrade_retention)_[a-f0-9]{32}$/.test(database) ||
    typeof installationId !== "string" ||
    !/^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/.test(installationId) ||
    !["customer-self-hosted", "customer-managed"].includes(edition) ||
    !Array.isArray(migrations) || migrations.length === 0 || migrations.length > 4096
  ) throw new Error("academy_migration_target");

  const root = await mkdtemp(join(tmpdir(), "academy-fixture-"));
  try {
    const directory = join(root, "supabase", "migrations");
    await mkdir(directory, { mode: 0o700, recursive: true });
    let previous = "";
    let bytes = 0;
    for (const migration of migrations) {
      const { version, name, source } = migration ?? {};
      if (
        typeof version !== "string" || !/^\d{14}$/.test(version) ||
        version <= previous ||
        typeof name !== "string" || !/^[a-z0-9_]{1,236}$/.test(name) ||
        typeof source !== "string" || !source.isWellFormed() ||
        !source.trim() || source.includes("\0")
      ) throw new Error("academy_migration_source");
      bytes += Buffer.byteLength(source);
      if (bytes > 32 * 1024 ** 2) throw new Error("academy_migration_source");
      await writeFile(join(directory, version + "_" + name + ".sql"), source, {
        flag: "wx", mode: 0o600,
      });
      previous = version;
    }
    return await runPlanner([
      "academy-fixture", root, installationId, edition, container, database,
    ]);
  } finally {
    await rm(root, { recursive: true, force: true });
  }
}
