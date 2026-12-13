import assert from "node:assert/strict";
import {spawnSync} from "node:child_process";
import {mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync} from "node:fs";
import {tmpdir} from "node:os";
import {join} from "node:path";
import test from "node:test";
import {containerSql, dropTestDatabaseTemplate, prepareTestDatabaseTemplate,} from "./testing/database.mjs";

const container = "supabase_db_luminovia-portal-test-12345678";
const template = "portal_test_template_12345678";

test("the SQL transport rejects containers outside the local test installation", () => {
    for (const name of ["foreign-container", "supabase_db_luminovia-portal-hosted"])
        assert.throws(() => containerSql(name, "postgres"), /named local portal database/);
});

test("prepares one isolated template from every exact migration in version order", async () => {
    const commands = [];
    await prepareTestDatabaseTemplate({
        container,
        template,
        execute: async (sql, database) => commands.push({sql, database}),
    });
    const files = readdirSync(new URL("../supabase/migrations/", import.meta.url))
        .filter((name) => name.endsWith(".sql"))
        .sort();
    assert.equal(
        commands[0].sql,
        `create database ${template} template template0 encoding 'UTF8' lc_ctype 'C.UTF-8'`,
    );
    assert.equal(commands[0].database, "postgres");
    assert.equal(commands[1].database, template);
    assert.match(commands[1].sql, /create schema auth;create schema extensions/);
    assert.equal(commands.length, files.length + 2);
    for (let index = 0; index < files.length; index++) {
        assert.equal(commands[index + 2].database, template);
        assert.equal(
            commands[index + 2].sql,
            readFileSync(
                new URL(`../supabase/migrations/${files[index]}`, import.meta.url),
                "utf8",
            ),
        );
    }
});

test("refuses invalid template names and non-owned containers before SQL", async () => {
    let calls = 0;
    const execute = async () => calls++;
    await assert.rejects(
        prepareTestDatabaseTemplate({
            container,
            template: "postgres",
            execute,
        }),
        /random isolated SQL template/,
    );
    await assert.rejects(
        prepareTestDatabaseTemplate({
            container: "supabase_db_production",
            template,
            execute,
        }),
        /owned isolated portal test database/,
    );
    await dropTestDatabaseTemplate({container, template, execute});
    assert.equal(calls, 1);
});

test("drops exactly the current run's owned migration template", async () => {
    const commands = [];
    await dropTestDatabaseTemplate({
        container,
        template,
        execute: async (sql) => commands.push(sql),
    });
    assert.deepEqual(commands, [
        `drop database if exists ${template} with (force)`,
    ]);
});

// Exercise the real child lifecycle with a small local psql stand-in.
function runWithFakeDocker(t, mode, action) {
    const directory = mkdtempSync(join(tmpdir(), "portal-migration-lock-"));
    t.after(() => rmSync(directory, {force: true, recursive: true}));
    const trace = join(directory, "trace");
    writeFileSync(trace, "");
    writeFileSync(join(directory, "docker"), `#!/bin/sh
if [ "$PORTAL_FIXTURE_MODE" = clone ]; then
    printf '%s|%s\n' "$8" "$(cat)" >> "$PORTAL_FIXTURE_TRACE"
    exit 0
fi
if [ "$8" != postgres ]; then
    printf '%s\n' "unexpected replay SQL" >> "$PORTAL_FIXTURE_TRACE"
    exit 0
fi
IFS= read -r acquire
case "$acquire" in *pg_advisory_lock*) ;; *) exit 1 ;; esac
if [ "$PORTAL_FIXTURE_MODE" = broken_pipe ]; then exec 0<&-; fi
printf 'f\n'
case "$PORTAL_FIXTURE_MODE" in
    lost) exit 0 ;;
    broken_pipe) sleep 0.2; exit 0 ;;
esac
IFS= read -r release
case "$release" in *pg_advisory_unlock*) ;; *) exit 1 ;; esac
if [ "$PORTAL_FIXTURE_MODE" != no_release ]; then printf 't\n'; fi
`, {mode: 0o700});
    const module = new URL("./testing/database.mjs", import.meta.url).href;
    const result = spawnSync(process.execPath, ["--input-type=module", "-e", `
        import assert from 'node:assert/strict';
        import {containerSql, withMigrationReplayLock, withTestDatabase} from ${JSON.stringify(module)};
        const container = ${JSON.stringify(container)};
        ${action}
    `], {
        env: {
            ...process.env,
            PATH: `${directory}:${process.env.PATH}`,
            PORTAL_FIXTURE_MODE: mode,
            PORTAL_FIXTURE_TRACE: trace,
            PORTAL_DB_CONTAINER: container,
            PORTAL_TEST_DB_TEMPLATE: template,
        },
        encoding: "utf8",
        timeout: 5000,
    });
    assert.ifError(result.error);
    assert.equal(result.status, 0, result.stderr);
    return readFileSync(trace, "utf8");
}

test("losing the lock refuses the next SQL command and the replay result", (t) => {
    const trace = runWithFakeDocker(t, "lost", `
        const sql = containerSql(container, 'synthetic_database');
        await assert.rejects(withMigrationReplayLock(container, async () => {
            await new Promise(resolve => setTimeout(resolve, 100));
            await sql('select 1');
        }), /Migration lock was lost/);
    `);
    assert.equal(trace, "");
});

test("a broken lock pipe rejects without crashing the caller", (t) => {
    runWithFakeDocker(t, "broken_pipe", `
        await assert.rejects(withMigrationReplayLock(container, async () => {}), /Migration lock/);
    `);
});

test("release must be acknowledged and cleanup preserves the original failing assertion", (t) => {
    runWithFakeDocker(t, "no_release", `
        await assert.rejects(withMigrationReplayLock(container, async () => {}), /without confirming release/);
        const failure = new Error('Migration assertion failed');
        await assert.rejects(withMigrationReplayLock(container, async () => { throw failure; }), (error) => error === failure);
    `);
    runWithFakeDocker(t, "success", `
        assert.equal(await withMigrationReplayLock(container, async () => 'checked'), 'checked');
    `);
});

test("a current fixture clones once and uses the same bounded database name for SQL and cleanup", (t) => {
    const trace = runWithFakeDocker(t, "clone", `
        await withTestDatabase('academy_course_participation_report', async ({sql, database}) => {
            assert.equal(database.length, 63);
            assert.match(database, /_[a-f0-9]{32}$/);
            await sql('select true');
        });
    `);
    const [create, check, drop] = trace.trimEnd().split("\n");
    const [database, sql] = check.split("|");
    assert.equal(sql, "select true");
    assert.equal(create, `postgres|create database ${database} template ${template}`);
    assert.equal(drop, `postgres|drop database if exists ${database} with (force)`);
});
