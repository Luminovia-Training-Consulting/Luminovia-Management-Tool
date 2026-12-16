/** Cache one reviewed byte snapshot per replay test process. */
import { resolve } from "node:path";
import { migrationFiles } from "../migration-history.mjs";

const directory = resolve(import.meta.dirname, "../../supabase/migrations");
let snapshot;
function files() {
  return snapshot ??= migrationFiles(directory);
}

export function migrationNames() {
  return [...files().keys()];
}

export async function readMigrationText(name) {
  const source = files().get(name);
  if (!source) throw new Error("Unknown migration: " + name);
  return source.toString("utf8");
}
