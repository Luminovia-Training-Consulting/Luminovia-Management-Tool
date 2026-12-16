/** Resolve a compact immutable prefix and separately reviewed forward files.
 * The pinned payload is the manifest plus the exact release bytes from d9d0bed6.
 * It authenticates paths as well as contents independently of gzip settings.
 */
import { createHash } from "node:crypto";
import { lstatSync, readFileSync, readdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { gunzipSync } from "node:zlib";

export const archivePath = "supabase/migration-history.gz";
const prefixDigest =
  "d4d4ad2f3864f30503f37fcf3b2bb615d13424711d578f2344da18103c4fdea3";
const lastPrefixVersion = "20261213161000";
const digest = (data) => createHash("sha256").update(data).digest("hex");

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
  const raw = gunzipSync(buffer, {
    maxOutputLength: 10 * 1024 * 1024,
  });
  if (digest(raw) !== prefixDigest)
    throw new Error("Migration history does not match the reviewed release");
  const end = raw.indexOf("\n\n");
  const [format, header, ...lines] = raw
    .subarray(0, end)
    .toString("utf8")
    .split("\n");
  if (
    end < 0 ||
    format !== "luminovia-migrations-v1" ||
    header !== "version\tfilename\tsize\tsha256"
  )
    throw new Error("Invalid migration history header");
  const entries = new Map();
  let offset = end + 2,
    previous = "";
  for (const line of lines) {
    const [version, name, size, hash] = line.split("\t");
    const bytes = raw.subarray(offset, offset + Number(size));
    if (
      !/^\d{14}_[a-z0-9_]+\.sql$/.test(name) ||
      name.slice(0, 14) !== version ||
      version <= previous ||
      String(bytes.length) !== size ||
      digest(bytes) !== hash
    )
      throw new Error("Invalid migration history entry");
    entries.set(name, bytes);
    previous = version;
    offset += bytes.length;
  }
  if (
    offset !== raw.length ||
    previous !== lastPrefixVersion ||
    entries.size !== 784
  )
    throw new Error("Incomplete migration history");
  return entries;
}

/** The returned buffers are consumed in memory, never extracted over a checkout. */
export function migrationSources(root, tracked) {
  const archived = prefix(root, tracked);
  return { archived, loose: migrationTail(root, archived.size > 0) };
}

function migrationTail(root, hasBaseline) {
  const base = join(root, "supabase");
  const directory = join(base, "migrations");
  if (!lstatSync(base).isDirectory())
    throw new Error("Invalid migration source directory");
  const dir = lstatSync(directory, { throwIfNoEntry: false });
  if (!dir && hasBaseline) return [];
  if (!dir?.isDirectory())
    throw new Error("Invalid migration source directory");
  const loose = readdirSync(directory).sort();
  if (
    hasBaseline &&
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

/** Git identity for comparing packed bytes with the original tracked files. */
export function migrationBlobId(bytes) {
  return createHash("sha1")
    .update(`blob ${bytes.length}\0`)
    .update(bytes)
    .digest("hex");
}

// Use the planner from this checkout even when the source is a disposable
// fixture. The child never needs database credentials or application secrets.
async function stage(command, root, destination) {
  requireReplayMode();
  const { academyPlanner } = await import("./academy-planner.mjs");
  const { execFile } = await import("node:child_process");
  const binary = academyPlanner();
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
    migrationTail(root, false);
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
