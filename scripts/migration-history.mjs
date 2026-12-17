/** Resolve a compact immutable prefix and separately reviewed forward files.
 * The pinned payload is the manifest plus the exact release bytes from d9d0bed6.
 * It authenticates paths as well as contents independently of gzip settings.
 */
import { execFile, spawnSync } from "node:child_process";
import { lstatSync, readFileSync, readdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { promisify } from "node:util";
import { fileURLToPath } from "node:url";

export const archivePath = "supabase/migration-history.gz";
const checkout = fileURLToPath(new URL("../", import.meta.url));
export function buildEnvironment() {
  const env = { CARGO_PROFILE_DEV_DEBUG: "0", CARGO_INCREMENTAL: "0", CARGO_BUILD_JOBS: "1" };
  for (const key of ["PATH", "HOME", "CARGO_HOME", "RUSTUP_HOME", "TMPDIR"])
    if (process.env[key]) env[key] = process.env[key];
  return env;
}

let planner;
export function migrationPlanner() {
  if (planner) return planner;
  // The installed recovery unit has a read-only checkout and no build cache.
  // Never obtain an executable path from backup metadata or the environment.
  if (process.env.LUMINOVIA_INSTALLED_READER === "1") {
    const binary = "/opt/luminovia-recovery/bin/migration-history";
    const stat = lstatSync(binary);
    if (!stat.isFile() || stat.uid !== 0 || (stat.mode & 0o022) || !(stat.mode & 0o100))
      throw new Error("unsafe_installed_recovery_planner");
    planner = binary;
    return planner;
  }
  const env = buildEnvironment();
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

function prefix(root, tracked) {
  const path = join(root, archivePath);
  const info = lstatSync(path, { throwIfNoEntry: false });
  if (!info) {
    if (tracked?.has(archivePath))
      throw new Error("Missing tracked migration history");
    return new Map();
  }
  if (
    !info.isFile() ||
    info.size > 4 * 1024 * 1024 ||
    (tracked && !tracked.has(archivePath))
  )
    throw new Error("Invalid or untracked migration history");
  return decodeMigrationHistory(readFileSync(path));
}

export function decodeMigrationHistory(buffer) {
  if (buffer.length > 4 * 1024 * 1024)
    throw new Error("Migration history is too large");
  const result = spawnSync(migrationPlanner(), ["decode-prefix"], {
    env: {}, input: buffer, timeout: 120000, maxBuffer: 11 * 1024 * 1024,
  });
  const raw = result.stdout;
  if (result.status !== 0 || !raw)
    throw new Error("Migration history does not match the reviewed release");
  return parseSources(raw);
}

// 32 MiB of SQL plus at most 4,096 filenames and lengths in the index.
const sourceOptions = { env: {}, timeout: 120000, maxBuffer: 34 * 1024 * 1024, encoding: "buffer" };
const sourceArgs = directory => ["source-files", resolve(directory instanceof URL ? fileURLToPath(directory) : directory)];
const execute = promisify(execFile);

export function migrationFiles(directory) {
  const result = spawnSync(migrationPlanner(), sourceArgs(directory), sourceOptions);
  if (result.status !== 0 || !result.stdout)
    throw new Error("Could not validate migration sources");
  return parseSources(result.stdout);
}

export async function readMigrationFiles(directory) {
  const { stdout } = await execute(migrationPlanner(), sourceArgs(directory), sourceOptions);
  return parseSources(stdout);
}

function parseSources(raw) {
  const end = raw.indexOf("\n");
  if (end < 0) throw new Error("Missing migration index");
  const entries = new Map();
  let offset = end + 1;
  for (const [name, size] of JSON.parse(raw.toString("utf8", 0, end))) {
    if (!Number.isSafeInteger(size) || size <= 0 || offset + size > raw.length || entries.has(name))
      throw new Error("Invalid migration index");
    entries.set(name, raw.subarray(offset, offset + size));
    offset += size;
  }
  if (offset !== raw.length || !entries.size)
    throw new Error("Incomplete migration history");
  return entries;
}

export function startupDigest(root) {
  const result = spawnSync(migrationPlanner(), ["startup-digest", resolve(root)], {
    env: {}, encoding: "utf8", timeout: 120000, maxBuffer: 4096,
    stdio: ["ignore", "pipe", "pipe"],
  });
  if (result.status !== 0 || !/^[a-f0-9]{64}\n$/.test(result.stdout)) {
    const empty = result.stderr?.match(/Migration \d{14}_[a-z0-9_]+\.sql is empty\. Complete it before starting\./);
    throw new Error(empty?.[0] ?? "Could not verify migration sources before startup.");
  }
  return result.stdout.trim();
}

/** The returned buffers are consumed in memory, never extracted over a checkout. */
export function migrationSources(root, tracked) {
  const archived = prefix(root, tracked);
  return { archived, loose: migrationTail(root, [...archived.keys()].at(-1)?.slice(0, 14)) };
}

function migrationTail(root, lastPrefixVersion) {
  const base = join(root, "supabase");
  const directory = join(base, "migrations");
  if (!lstatSync(base).isDirectory())
    throw new Error("Invalid migration source directory");
  const dir = lstatSync(directory, { throwIfNoEntry: false });
  if (!dir && lastPrefixVersion) return [];
  if (!dir?.isDirectory())
    throw new Error("Invalid migration source directory");
  const loose = readdirSync(directory).sort();
  if (
    lastPrefixVersion &&
    loose.some(
      (name) =>
        !/^\d{14}_[a-z0-9_]+\.sql$/.test(name) ||
        name.slice(0, 14) <= lastPrefixVersion,
    )
  )
    throw new Error("Migration overlaps or predates the archived history");
  return loose;
}

export function storageOnlyMode() {
  const mode = process.env.PORTAL_RUST_STORAGE_ONLY ?? "0";
  if (mode !== "0" && mode !== "1")
    throw new Error("Invalid PORTAL_RUST_STORAGE_ONLY value.");
  return mode === "1";
}

export function requireReplayMode() {
  if (storageOnlyMode())
    throw new Error("Storage-only mode forbids SQL replay. Use a separate isolated rehearsal.");
}

// Use the planner from this checkout even when the source is a disposable
// fixture. The child never needs database credentials or application secrets.
async function stage(command, root, destination) {
  requireReplayMode();
  const { execFile } = await import("node:child_process");
  const binary = migrationPlanner();
  await new Promise((accept, reject) => {
    execFile(binary, [command, resolve(root), resolve(destination)], {
      env: {}, timeout: 120000, maxBuffer: 4096, encoding: "utf8",
    }, (error, stdout, stderr) => {
      if (!error && stdout === "staged\n") return accept();
      if (error?.code === 2 && stderr === "destination-exists\n")
        return reject(Object.assign(new Error("Staging destination exists"), { code: "EEXIST" }));
      reject(new Error("Rust migration staging failed"));
    });
  });
}

export function stageMigrationDirectory(root, directory) {
  return stage("stage-migrations", root, directory);
}

/** Leave loose local checkouts in place. A compact checkout is staged in a
 * private workspace and cleaned up even if the CLI callback is cancelled. */
export async function withMigrationWorkspace(root, parent, operation) {
  requireReplayMode();
  if (!lstatSync(join(root, archivePath), { throwIfNoEntry: false })) {
    migrationTail(root);
    return operation(root);
  }
  const { mkdtemp, rm } = await import("node:fs/promises");
  const cwd = await mkdtemp(join(parent, "migration-cli-"));
  try {
    await stage("stage-workspace", root, join(cwd, "supabase"));
    return await operation(cwd);
  } finally {
    await rm(cwd, { recursive: true, force: true });
  }
}
