import assert from "node:assert/strict";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { execFileSync } from "node:child_process";
import { tmpdir } from "node:os";
import { join, sep } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import test from "node:test";
import { packedHistory } from "./testing/packed-history.mjs";
import { archivePath } from "./migration-history.mjs";
import { readMigrationSourceInventory } from "./migration-source-inventory.mjs";

const cargoManifest = fileURLToPath(new URL("./revamp/migration-history/Cargo.toml", import.meta.url));
async function packMigrations(directory) {
  const output = await mkdtemp(join(tmpdir(), "sql-bundle-output-"));
  try {
    let result;
    try {
      result = execFileSync("cargo", ["run", "--quiet", "--locked", "--manifest-path", cargoManifest,
        "--", "zip", directory, output], { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], maxBuffer: 1024 * 1024 });
    } catch (error) {
      throw new Error(String(error.stderr || error.stdout || error.message), { cause: error });
    }
    const metadata = JSON.parse(result.trim());
    const bytes = await readFile(join(output, `migrations-${metadata.fingerprint}.zip`));
    return { ...metadata, bytes };
  } finally {
    await rm(output, { recursive: true, force: true });
  }
}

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

test("the API inventory and portable ZIP include the pinned prefix and later SQL", async (t) => {
  const root = await mkdtemp(join(tmpdir(), "sql-archive-"));
  t.after(() => rm(root, { recursive: true, force: true }));
  const directory = join(root, "supabase/migrations");
  await mkdir(join(root, "supabase"));
  await writeFile(
    join(root, archivePath),
    packedHistory(join(import.meta.dirname, "..")),
  );
  const prefix = await readMigrationSourceInventory(directory);
  assert.equal(prefix.count, 784);
  assert.equal(prefix.latestVersion, "20261213161000");
  await mkdir(directory);
  await writeFile(join(directory, "20990101000000_forward.sql"), "select 1;");
  const api = await readMigrationSourceInventory(
    pathToFileURL(directory + sep),
  );
  const bundle = await packMigrations(directory);
  assert.equal(api.count, 785);
  assert.equal(api.latestVersion, "20990101000000");
  assert.equal(bundle.count, api.count);
  assert.equal(bundle.fingerprint, api.fingerprint);
  await writeFile(join(directory, "20261213161000_overlap.sql"), "select 2;");
  await assert.rejects(packMigrations(directory), /overlaps/);
  await assert.rejects(readMigrationSourceInventory(directory), /overlaps/);
});

test("the CLI sees the complete pinned input and cleanup also runs on cancellation", async (t) => {
  const { withMigrationWorkspace } = await import("./migration-history.mjs");
  const { migrationDigest } = await import("./runtime-lib.mjs");
  const { readFile, readdir } = await import("node:fs/promises");
  const root = await mkdtemp(join(tmpdir(), "archive-cli-"));
  t.after(() => rm(root, { recursive: true, force: true }));
  const db = join(root, "supabase");
  await mkdir(join(db, "migrations"), { recursive: true });
  await mkdir(join(db, "templates"));
  await writeFile(join(db, "templates/invite.html"), "invite");
  await writeFile(join(db, "config.toml"), 'project_id = "fixture"');
  await writeFile(join(db, "migrations/20990101000000_next.sql"), "select 1;");
  assert.equal(await withMigrationWorkspace(root, root, (cwd) => cwd), root);
  await writeFile(
    join(root, archivePath),
    packedHistory(join(import.meta.dirname, "..")),
  );
  const expected = migrationDigest(root);
  await assert.rejects(
    withMigrationWorkspace(root, root, async (cwd) => {
      assert.notEqual(cwd, root);
      assert.equal(migrationDigest(cwd), expected);
      assert.equal(
        await readFile(join(cwd, "supabase/templates/invite.html"), "utf8"),
        "invite",
      );
      assert.equal(
        (await readdir(join(cwd, "supabase/migrations"))).length,
        785,
      );
      throw new Error("cancel CLI");
    }),
    /cancel CLI/,
  );
  assert.deepEqual(await readdir(root), ["supabase"]);
  assert.equal((await readdir(join(db, "migrations"))).length, 1);
});

test("test fixtures read only inventoried SQL and cannot reorder the next replay", async () => {
  const { migrationNames, readMigrationText } =
    await import("./testing/migration-files.mjs");
  const { readMigrationFiles } =
    await import("./migration-source-inventory.mjs");
  const inputs = await readMigrationFiles(
    new URL("../supabase/migrations/", import.meta.url),
  );
  const names = migrationNames();
  assert.deepEqual(names, [...inputs.keys()]);
  names.reverse().pop();
  assert.deepEqual(migrationNames(), [...inputs.keys()]);
  for (const [name, bytes] of inputs) {
    assert.equal(await readMigrationText(name), bytes.toString("utf8"), name);
  }
  await assert.rejects(
    readMigrationText("../config.toml"),
    /Unknown migration/,
  );
  await assert.rejects(
    readMigrationText("20991231999999_missing.sql"),
    /Unknown migration/,
  );
});

test("rehearsal staging uses the full inventory and refuses an existing target", async (t) => {
  const { stageMigrationDirectory } = await import("./migration-history.mjs");
  const base = await mkdtemp(join(tmpdir(), "rehearsal-history-"));
  t.after(() => rm(base, { recursive: true, force: true }));
  const target = join(base, "migrations");
  const checkout = join(import.meta.dirname, "..");
  await stageMigrationDirectory(checkout, target);
  assert.deepEqual(
    await readMigrationSourceInventory(target),
    await readMigrationSourceInventory(join(checkout, "supabase/migrations")),
  );
  await assert.rejects(stageMigrationDirectory(checkout, target), {
    code: "EEXIST",
  });
});
