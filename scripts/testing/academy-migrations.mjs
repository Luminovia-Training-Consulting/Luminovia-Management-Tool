/** Independent test oracle for the Rust Academy release inventory. */
import { join } from "node:path";
import { createHash } from "node:crypto";
import { migrationSources } from "../migration-history.mjs";
import { fileURLToPath } from "node:url";
import { readFile } from "node:fs/promises";

const filenamePattern = /^(\d{14})_([a-z0-9_]+)\.sql$/;
const checkout = fileURLToPath(new URL("../../", import.meta.url));

export async function loadAcademyMigrations(root = checkout) {
  const { archived, loose } = migrationSources(root);
  return Promise.all(
    [...archived.keys(), ...loose].map(async (filename) => {
      const match = filenamePattern.exec(filename);
      if (!match) throw new Error("academy_migration_filename");
      const [, version, name] = match;
      return {
        version,
        name,
        source:
          archived.get(filename)?.toString("utf8") ??
          (await readFile(join(root, "supabase/migrations", filename), "utf8")),
      };
    }),
  );
}

/** Match the monitor's ordered, byte-exact ledger aggregate without exposing SQL. */
export function academyMigrationInventory(migrations) {
  const entries = migrations.map(
    ({ version, source }) =>
      version + ":" + createHash("sha256").update(source).digest("hex"),
  );
  return {
    count: entries.length,
    last_version: migrations.at(-1).version,
    sha256: createHash("sha256").update(entries.join("\n")).digest("hex"),
  };
}
