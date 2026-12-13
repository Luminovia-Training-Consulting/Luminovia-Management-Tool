/** A test process replays one checkout. Resolve its reviewed prefix only once,
 * including when historical fixtures read individual migrations out of order. */
import { lstatSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { migrationSources } from "../migration-history.mjs";

const root = resolve(import.meta.dirname, "../..");
let snapshot;
function files() {
  if (snapshot) return snapshot;
  const { archived, loose } = migrationSources(root);
  const names = new Set(archived.keys());
  let previous = [...names].at(-1)?.slice(0, 14);
  for (const name of loose) {
    const version = name.slice(0, 14);
    if (
      !/^\d{14}_[a-z0-9_]+\.sql$/.test(name) ||
      version === previous ||
      !lstatSync(join(root, "supabase/migrations", name)).isFile()
    )
      throw new Error("Unexpected or duplicate migration: " + name);
    names.add(name);
    previous = version;
  }
  if (!names.size) throw new Error("Empty migration history");
  snapshot = { archived, names };
  return snapshot;
}

export function migrationNames() {
  return [...files().names];
}

export async function readMigrationText(name) {
  const { archived, names } = files();
  if (!names.has(name)) throw new Error("Unknown migration: " + name);
  return (
    archived.get(name)?.toString("utf8") ??
    readFile(join(root, "supabase/migrations", name), "utf8")
  );
}
