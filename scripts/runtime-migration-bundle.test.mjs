import assert from "node:assert/strict";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, sep } from "node:path";
import { pathToFileURL } from "node:url";
import test from "node:test";
import { packMigrations } from "./pack-migrations.mjs";
import { readMigrationSourceInventory } from "./migration-source-inventory.mjs";

test("the SQL bundle retains exact bytes, version order and API fingerprint", async (t) => {
  const dir = await mkdtemp(join(tmpdir(), "sql-bundle-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  await assert.rejects(packMigrations(dir), /Empty/);
  await writeFile(join(dir, "20261202000000_second.sql"), "select 'über';\r\n");
  await writeFile(join(dir, "20261201000000_first.sql"), "select 1;");
  const bundle = await packMigrations(dir);
  const api = await readMigrationSourceInventory(pathToFileURL(dir + sep));
  assert.equal(bundle.count, 2);
  assert.equal(bundle.fingerprint, api.fingerprint);
  assert.deepEqual((await packMigrations(dir)).bytes, bundle.bytes);
  await writeFile(join(dir, "20261202000000_other.sql"), "select 3;");
  await assert.rejects(packMigrations(dir), /duplicate version/);
  await writeFile(join(dir, ".env"), "fictional");
  await assert.rejects(packMigrations(dir), /Unexpected migration file/);
});
