/** Resolve a compact immutable prefix and separately reviewed forward files.
 * The pinned payload is the manifest plus the exact release bytes from d9d0bed6.
 * It authenticates paths as well as contents independently of gzip settings.
 */
import { createHash } from "node:crypto";
import { lstatSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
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

// The controller verifies the version and content inventory against installed
// rows. Image proofs additionally bind the exact reviewed filenames.
const installedPrefix = Object.freeze({
  count: 784,
  through: lastPrefixVersion,
  sha256: "c2024add8f4ad4d00782487dba8aa62aadd6a9ec53df74dedc50f05004b71110",
});
export const installedInventorySha256 =
  "0fb36a6501960888456504782d5cae634b06ce7127e0a1099ab7e91bbe2c3f3b";

export function matchesInstalledInventory(entries) {
  if (
    !Array.isArray(entries) ||
    entries.length !== installedPrefix.count ||
    digest(JSON.stringify(entries)) !== installedInventorySha256
  )
    return false;
  const rows = entries.map(({ path, sha256 }) => ({
    sha256,
    version: path.slice("supabase/migrations/".length).slice(0, 14),
  }));
  return (
    rows.at(-1).version === installedPrefix.through &&
    digest(JSON.stringify(rows)) === installedPrefix.sha256
  );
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

export function storageOnlyHistory(root, tracked, build) {
  const history = installedHistory(root, tracked, build);
  if (history.loose.length)
    throw new Error("Storage-only releases cannot include SQL migrations.");
  return history;
}

export function installedHistory(root, tracked, build) {
  if (build !== "d9d0bed6")
    throw new Error("Unverified installed migration baseline.");
  const info = lstatSync(join(root, archivePath), { throwIfNoEntry: false });
  if (info || tracked?.has(archivePath)) {
    if (!info?.isFile() || info.size > 4 * 1024 * 1024 ||
        (tracked && !tracked.has(archivePath)) ||
        digest(readFileSync(join(root, archivePath))) !==
          "afdb96f29ec8011e1768913fc642983dc3828f56da44d0c51ce3254e98f48e3f")
      throw new Error("Unverified installed migration baseline.");
  }
  return {
    archived: new Map(),
    loose: migrationTail(root, true),
    installed: { ...installedPrefix },
  };
}

/** Git identity for comparing packed bytes with the original tracked files. */
export function migrationBlobId(bytes) {
  return createHash("sha1")
    .update(`blob ${bytes.length}\0`)
    .update(bytes)
    .digest("hex");
}

/** Expand all inputs only into a fresh directory owned by a disposable
 * rehearsal. The caller removes the entire workspace on any failure. */
export async function stageMigrationDirectory(root, directory) {
  requireReplayMode();
  await writeMigrations(root, directory, migrationSources(root));
}

async function writeMigrations(root, directory, { archived, loose }) {
  const { mkdir, writeFile } = await import("node:fs/promises");
  const names = [...archived.keys(), ...loose];
  if (!names.length) throw new Error("Empty migration history");
  await mkdir(directory, { mode: 0o700 });
  let previous;
  for (const name of names) {
    const version = name.slice(0, 14);
    if (!/^\d{14}_[a-z0-9_]+\.sql$/.test(name) || previous === version)
      throw new Error("Invalid or duplicate migration");
    previous = version;
    const source = join(root, "supabase/migrations", name);
    if (!archived.has(name) && !lstatSync(source).isFile())
      throw new Error("Expected a regular migration file");
    await writeFile(
      join(directory, name),
      archived.get(name) ?? readFileSync(source),
      { flag: "wx", mode: 0o600 },
    );
  }
}

/** The local Supabase CLI expects ordinary filenames. Keep the source tree
 * untouched and use the same staged input for initial creation and db push.
 * The Edge runtime starts separately from the original project directory. */
export async function withMigrationWorkspace(root, parent, operation) {
  requireReplayMode();
  const inputs = migrationSources(root);
  if (!inputs.archived.size) return operation(root);
  const { mkdir, mkdtemp, rm, writeFile } = await import("node:fs/promises");
  const cwd = await mkdtemp(join(parent, "migration-cli-"));
  try {
    const source = join(root, "supabase");
    const target = join(cwd, "supabase");
    await mkdir(target);
    await mkdir(join(target, "templates"));
    const copy = async (relative) => {
      const file = join(source, relative);
      if (!lstatSync(file).isFile())
        throw new Error("Expected a regular local Supabase input");
      await writeFile(join(target, relative), readFileSync(file), {
        flag: "wx",
        mode: 0o600,
      });
    };
    await copy("config.toml");
    if (!lstatSync(join(source, "templates")).isDirectory())
      throw new Error("Expected a local templates directory");
    for (const name of readdirSync(join(source, "templates")))
      await copy(join("templates", name));
    await writeMigrations(root, join(target, "migrations"), inputs);
    return await operation(cwd);
  } finally {
    await rm(cwd, { recursive: true, force: true });
  }
}
