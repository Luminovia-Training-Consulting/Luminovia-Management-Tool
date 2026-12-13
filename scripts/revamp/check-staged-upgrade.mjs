/** Replay a pinned KVM source archive plus forward SQL in disposable PostgreSQL.
 * Run from an authenticated checkout with the same test container as the SQL suite.
 * The trusted pin is from d9d0bed6, never from the archive passed to this command.
 */
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import {
  copyFile,
  mkdir,
  mkdtemp,
  readFile,
  readdir,
  rm,
} from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../../", import.meta.url));
const [binary, archive] = process.argv.slice(2);
if (process.argv.length !== 4 || !binary || !archive)
  throw new Error(
    "Usage: node scripts/revamp/check-staged-upgrade.mjs BINARY ARCHIVE",
  );
assert.equal(process.env.PORTAL_TEST_MODE, "1");
assert.match(
  process.env.PORTAL_DB_CONTAINER ?? "",
  /^supabase_db_luminovia-portal-test-[a-zA-Z0-9_-]+$/,
);
const pin = "afdb96f29ec8011e1768913fc642983dc3828f56da44d0c51ce3254e98f48e3f";
const stage = await mkdtemp(join(tmpdir(), "luminovia-staged-upgrade-"));
try {
  const sources = join(root, "supabase/migrations");
  const staged = join(stage, "supabase/migrations");
  const forward = join(stage, "forward");
  await mkdir(join(stage, "supabase"));
  await mkdir(forward);
  const names = (await readdir(sources))
    .filter((name) => name.endsWith(".sql"))
    .sort();
  for (const name of names) {
    if (name.slice(0, 14) > "20261213161000")
      await copyFile(join(sources, name), join(forward, name));
  }
  execFileSync(
    resolve(binary),
    ["materialize", resolve(archive), pin, staged, forward],
    { stdio: "inherit" },
  );
  assert.deepEqual((await readdir(staged)).sort(), names);
  for (const name of names) {
    if (
      !(await readFile(join(staged, name))).equals(
        await readFile(join(sources, name)),
      )
    )
      throw new Error("Staged source mismatch: " + name);
  }
  await mkdir(join(stage, "scripts/testing"), { recursive: true });
  for (const file of [
    "testing/database.mjs",
    "testing/utf8-stream.mjs",
    "lecturer-invoice-history-db-tests.mjs",
    "sql-calculation-db-tests.mjs",
    "sql-calculation-inventory.mjs",
    "sql-calculation-baseline.json",
  ])
    await copyFile(join(root, "scripts", file), join(stage, "scripts", file));
  const env = { ...process.env };
  delete env.PORTAL_TEST_DB_TEMPLATE;
  for (const args of [
    ["scripts/sql-calculation-db-tests.mjs"],
    ["scripts/lecturer-invoice-history-db-tests.mjs", "--from-kvm-baseline"],
  ])
    execFileSync(process.execPath, args, { cwd: stage, env, stdio: "inherit" });
} finally {
  await rm(stage, { recursive: true, force: true });
}
