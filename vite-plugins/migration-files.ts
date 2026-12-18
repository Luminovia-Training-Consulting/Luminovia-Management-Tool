/** Cache one reviewed byte snapshot per frontend test process. */
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { gunzipSync } from "node:zlib";

const rootDir = resolve(import.meta.dirname, "..");
const archivePath = resolve(rootDir, "supabase/migration-history.gz");
const migrationsDir = resolve(rootDir, "supabase/migrations");

let snapshot: Map<string, string> | undefined;

function loadMigrations(): Map<string, string> {
  const entries = new Map<string, string>();
  if (existsSync(archivePath)) {
    const raw = gunzipSync(readFileSync(archivePath));
    const sep = raw.indexOf("\n\n");
    if (sep < 0) throw new Error("Missing migration manifest separator");
    const manifest = raw.subarray(0, sep + 1).toString("utf8");
    const lines = manifest.split("\n").filter(Boolean);
    let offset = sep + 2;
    for (const line of lines) {
      const parts = line.split("\t");
      if (parts.length !== 4 || !/^\d+$/.test(parts[0])) continue;
      const name = parts[1];
      const size = Number(parts[2]);
      entries.set(name, raw.subarray(offset, offset + size).toString("utf8"));
      offset += size;
    }
  }
  if (existsSync(migrationsDir)) {
    for (const name of readdirSync(migrationsDir).sort()) {
      if (name.endsWith(".sql")) {
        entries.set(name, readFileSync(resolve(migrationsDir, name), "utf8"));
      }
    }
  }
  return entries;
}

function files(): Map<string, string> {
  return (snapshot ??= loadMigrations());
}

export function migrationNames(): string[] {
  return [...files().keys()];
}

export async function readMigrationText(name: string): Promise<string> {
  const source = files().get(name);
  if (source === undefined) throw new Error("Unknown migration: " + name);
  return source;
}
