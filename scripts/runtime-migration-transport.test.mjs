import {readMigrationFiles} from "./migration-source-inventory.mjs";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

const directory = new URL("../supabase/migrations/", import.meta.url);
const inputs = await readMigrationFiles(directory);
const files = [...inputs.keys()];
const module = new URL("./testing/database.mjs", import.meta.url).href;

// Exercise the actual subprocess protocol with an inclusive historical ceiling.
function replay(t, fail, scenario) {
  const dir = mkdtempSync(join(tmpdir(), "portal-replay-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(
    join(dir, "docker"),
    `#!/bin/sh
IFS= read -r first || :
case "$first" in
    *pg_advisory_lock*) echo f; read -r release; echo t; exit 0 ;;
    "create database "*) exit 0 ;;
    "drop database "*) echo drop >> "$TRACE"; exit 0 ;;
    "create schema auth;"*) cat >/dev/null; exit 0 ;;
esac
echo start >> "$TRACE"
printf '%s\\n' "$first" >> "$SQL"
while IFS= read -r line; do
    case "$line" in
        '\\echo '*) echo done >> "$TRACE"
            if [ "$FAIL" = yes ]; then echo rejected >&2; exit 3; fi
            echo "\${line#* }" ;;
        *) printf '%s\\n' "$line" >> "$SQL" ;;
    esac
done
`,
    { mode: 0o700 },
  );
  const result = spawnSync(
    process.execPath,
    [
      "--input-type=module",
      "-e",
      scenario ??
        `
        import {withTestDatabase} from ${JSON.stringify(module)};
        await withTestDatabase("history", async () => console.log("checked"), {
            migrationsThrough: "${files[1].slice(0, 14)}",
        });
    `,
    ],
    {
      env: {
        ...process.env,
        PATH: `${dir}:${process.env.PATH}`,
        PORTAL_DB_CONTAINER: "supabase_db_luminovia-portal-test-12345678",
        PORTAL_TEST_DB_TEMPLATE: "portal_test_template_12345678",
        TRACE: join(dir, "trace"),
        SQL: join(dir, "sql"),
        FAIL: fail ? "yes" : "no",
      },
      encoding: "utf8",
      timeout: 5000,
    },
  );
  assert.ifError(result.error);
  return {
    result,
    trace: readFileSync(join(dir, "trace"), "utf8"),
    sql: readFileSync(join(dir, "sql"), "utf8"),
  };
}

const source = (index) =>
  inputs.get(files[index]).toString("utf8");

test("historical replay uses one process, reconnecting between exact sources through the ceiling", (t) => {
  const { result, trace, sql } = replay(t, false);
  assert.equal(result.status, 0, result.stderr);
  assert.equal(result.stdout, "checked\n");
  assert.equal(trace, "start\ndone\ndone\ndrop\n");
  assert.equal(sql, `${source(0)}\n;\n\\connect -\n${source(1)}\n;\n`);
});

test("replay reports the failed migration, stops before the next and drops the fixture", (t) => {
  const { result, trace, sql } = replay(t, true);
  assert.notEqual(result.status, 0);
  assert.ok(result.stderr.includes(files[0]));
  assert.match(result.stderr, /rejected/);
  assert.equal(result.stdout, "");
  assert.equal(trace, "start\ndone\ndrop\n");
  assert.equal(sql, `${source(0)}\n;\n`);
});

const stagedHistory = (failSetup) => `
  import { replayFixtureHistory } from ${JSON.stringify(module)};
  import { appendFileSync } from "node:fs";
  await replayFixtureHistory(process.env.PORTAL_DB_CONTAINER, "chat_test_" + "a".repeat(32), {
    sources: new Map([["predecessor", "select 1;"], ["upgrade", "select 2;"]]),
    before: "upgrade",
    setup: async () => {
      appendFileSync(process.env.TRACE, "setup\\n");
      if (${failSetup}) throw new Error("seed failed");
    },
  });
`;

test("custom history seeds between acknowledged migrations without relaunching the transport", (t) => {
  const { result, trace, sql } = replay(t, false, stagedHistory(false));
  assert.equal(result.status, 0, result.stderr);
  assert.equal(trace, "start\ndone\nsetup\ndone\n");
  assert.equal(sql, "select 1;\n;\n\\connect -\nselect 2;\n;\n");
});

test("a failed historical setup stops before the next migration", (t) => {
  const { result, trace, sql } = replay(t, false, stagedHistory(true));
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /seed failed/);
  assert.equal(trace, "start\ndone\nsetup\n");
  assert.equal(sql, "select 1;\n;\n");
});

test("a missing migration boundary or non-fixture database fails before opening a connection", async () => {
  const { replayFixtureHistory } = await import(module);
  const container = "supabase_db_luminovia-portal-test-12345678";
  const sources = new Map([["predecessor", "select 1;"]]);
  await assert.rejects(
    replayFixtureHistory(container, "postgres", { sources }),
    /isolated fixture/,
  );
  await assert.rejects(
    replayFixtureHistory(container, "history_" + "a".repeat(32), {
      sources,
      before: "absent",
      setup: () => assert.fail(),
    }),
    /existing migration boundary/,
  );
});

test("standalone SQL discovery owns only the template it creates", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "portal-suites-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const scripts = join(dir, "scripts");
  mkdirSync(scripts);
  const runner = join(scripts, "db-test.sh");
  writeFileSync(runner, readFileSync(new URL("./db-test.sh", import.meta.url)));
  for (const name of ["b-db-tests", "a-db-tests", "other"]) {
    writeFileSync(join(scripts, name + ".mjs"), "");
  }
  writeFileSync(
    join(dir, "node"),
    `#!/bin/sh
if [ "$1" = -p ]; then echo 11223344; exit 0; fi
echo "$*"
if [ "$1" = "$FAIL" ]; then exit 7; fi
`,
    { mode: 0o700 },
  );
  writeFileSync(join(dir, "npx"), '#!/bin/sh\necho "$3"\n', { mode: 0o700 });
  const run = (env, ...args) =>
    spawnSync("bash", [runner, ...args], {
      encoding: "utf8",
      env: { PATH: dir + ":" + process.env.PATH, ...env },
    });
  const owned = {
    PORTAL_TEST_MODE: "1",
    PORTAL_DB_CONTAINER: "supabase_db_luminovia-portal-test-11223344",
  };
  const prepare = "scripts/testing/prepare-database-template.mjs";
  const core = "scripts/db-rpc-tests.mjs";
  const suites = ["scripts/a-db-tests.mjs", "scripts/b-db-tests.mjs"];
  const denied = run({});
  assert.equal(denied.status, 1);
  assert.equal(denied.stdout, "");
  const check = (result, steps, status = 0) => {
    assert.equal(result.status, status, result.stderr);
    assert.deepEqual(result.stdout.trim().split("\n"), steps);
  };
  check(run(owned, "--core"), [core, "db", "db"]);
  check(
    run({ ...owned, PORTAL_TEST_DB_TEMPLATE: "portal_test_template_11223344" }),
    [core, ...suites, "db", "db"],
  );
  check(run(owned), [
    prepare,
    core,
    ...suites,
    "db",
    "db",
    prepare + " --drop",
  ]);
  check(
    run({ ...owned, FAIL: suites[0] }),
    [prepare, core, suites[0], prepare + " --drop"],
    7,
  );
});
