/**
 * Creates an owned database for each SQL check. Canonical runners may clone a
 * per-run replayed migration template; historical-bound tests still replay.
 * Auth helpers are emulated for role tests, not native Auth/HTTP verification.
 */
import {AsyncLocalStorage} from "node:async_hooks";
import {spawn} from "node:child_process";
import {readdir, readFile} from "node:fs/promises";
import {randomUUID} from "node:crypto";
import {createInterface} from "node:readline";
import {collectUtf8} from "./utf8-stream.mjs";

const migrationReplay = new AsyncLocalStorage();

/** Quotes one SQL literal; database names and other identifiers have separate validation. */
export const quoteSql = (value) => `'${String(value).replaceAll("'", "''")}'`;

/** Applies the permission helper from the current password-only migration to
 * historical schema snapshots that intentionally stop before the auth-policy
 * migration. Keeps those module tests representative of the current runtime. */
export async function applyPasswordOnlyPermissionPolicy(sql) {
    const migrations = await readdir(
        new URL("../../supabase/migrations/", import.meta.url),
    );
    const migration = migrations.find((name) =>
        /^\d{14}_remove_mfa_and_assurance_gates\.sql$/.test(name),
    );
    if (!migration)
        throw new Error("Current password-only permission migration is missing.");
    const source = await readFile(
        new URL(`../../supabase/migrations/${migration}`, import.meta.url),
        "utf8",
    );
    const definition = source.match(
        /create or replace function private\.has_permission\(p_permission text\)[\s\S]*?\$\$;/i,
    )?.[0];
    if (!definition)
        throw new Error("Current password-only permission policy is missing.");
    await sql(definition);
}

const ownedTemplate = (value) => {
    if (!/^portal_test_template_[a-f0-9]{8}$/.test(value ?? ""))
        throw new Error(
            "Only this run's random isolated SQL template is permitted.",
        );
    return value;
};

/** Streams SQL to psql in a permitted local test container and owned database. */
export function containerSql(container, database, {verbose = false} = {}) {
    if (
        !/^supabase_db_luminovia-portal(?:-test(?:-[a-zA-Z0-9_-]+)?)?$/.test(container)
    )
        throw new Error(
            "Only the named local portal database container is permitted.",
        );
    return (text, target = database) =>
        new Promise((resolve, reject) => {
            // Every SQL connection opened during this replay follows its lock.
            migrationReplay.getStore()?.();
            const child = spawn(
                "docker",
                [
                    "exec", "-i", container, "psql", "-U", "postgres", "-d", target,
                    "-X", "-qAt", "-v", "ON_ERROR_STOP=1",
                    ...(verbose ? ["-v", "VERBOSITY=verbose"] : []),
                ],
                {stdio: ["pipe", "pipe", "pipe"]},
            );
            const stdout = collectUtf8(child.stdout);
            const stderr = collectUtf8(child.stderr);
            let inputError;
            child.on("error", reject);
            child.stdin.on("error", (error) => { inputError = error; });
            child.on("close", (code) => {
                const out = stdout();
                const err = stderr();
                if (code !== 0) reject(new Error(err || out || `psql exited with status ${code}`));
                else if (inputError) reject(inputError);
                else resolve(out.trim());
            });
            child.stdin.end(text);
        });
}

async function initializeDatabase(
    database,
    sql,
    migrationsThrough,
    template = "template0",
    container = process.env.PORTAL_DB_CONTAINER ?? "supabase_db_luminovia-portal",
) {
    await sql(`create database ${database} template ${template}`, "postgres");
    await sql(
        `create schema auth;create schema extensions;create table auth.users(id uuid primary key,email text,email_confirmed_at timestamptz,created_at timestamptz default clock_timestamp());
  create table auth.audit_log_entries(instance_id uuid,id uuid primary key,payload json,created_at timestamptz,ip_address varchar(64) not null default '');
  create function auth.uid() returns uuid language sql stable as $$select (nullif(current_setting('request.jwt.claims',true),'')::jsonb->>'sub')::uuid$$;
  create function auth.jwt() returns jsonb language sql stable as $$select coalesce(nullif(current_setting('request.jwt.claims',true),'')::jsonb,'{}'::jsonb)$$;
  grant usage on schema auth to authenticated,anon,service_role;grant execute on all functions in schema auth to authenticated,anon,service_role;`,
        database,
    );
    const files = (
        await readdir(new URL("../../supabase/migrations/", import.meta.url))
    )
        .filter(
            (name) =>
                name.endsWith(".sql") &&
                (migrationsThrough === undefined ||
                    name.slice(0, 14) <= migrationsThrough),
        )
        .sort();
    const replay = async () => {
        for (const file of files)
            await sql(
                await readFile(
                    new URL("../../supabase/migrations/" + file, import.meta.url),
                    "utf8",
                ),
                database,
            );
    };
    if (container) await withMigrationReplayLock(container, replay);
    else await replay();
}

/** Several historical SQL suites replay migrations into separate databases
 * concurrently in one PostgreSQL cluster. A few migrations alter cluster-wide
 * role settings, so serialize only migration replay across those databases. */
export async function withMigrationReplayLock(container, run) {
    if (
        !/^supabase_db_luminovia-portal(?:-test(?:-[a-zA-Z0-9_-]+)?)?$/.test(
            container,
        )
    )
        throw new Error(
            "Only an owned local portal migration container is permitted.",
        );
    const child = spawn(
        "docker",
        [
            "exec",
            "-i",
            container,
            "psql",
            "-U",
            "postgres",
            "-d",
            "postgres",
            "-X",
            "-qAt",
            "-v",
            "ON_ERROR_STOP=1",
        ],
        {stdio: ["pipe", "pipe", "pipe"]},
    );
    let acquired = false;
    let releasing = false;
    let released = false;
    let inputError;
    const stderr = collectUtf8(child.stderr);
    const ready = Promise.withResolvers();
    const closed = new Promise((resolve) => {
        child.once("close", (code) => {
            if (!acquired)
                ready.reject(inputError ?? new Error(stderr() || "Migration lock closed early"));
            resolve(code);
        });
    });
    child.once("error", ready.reject);
    child.stdin.on("error", (error) => {
        inputError = error;
        if (!acquired) ready.reject(error);
    });
    const output = createInterface({input: child.stdout});
    output.on("line", (line) => {
        if (!acquired && (line === "t" || line === "f")) {
            acquired = true;
            ready.resolve();
        } else if (releasing && line === "t") {
            released = true;
        }
    });
    const assertHeld = () => {
        if (inputError || child.exitCode !== null || child.signalCode !== null)
            throw new Error("Migration lock was lost during replay", {cause: inputError});
    };
    child.stdin.write(
        "select pg_catalog.pg_advisory_lock(1129740097,2048) is null;\n",
    );
    let failure;
    let result;
    try {
        await ready.promise;
        assertHeld();
        result = await migrationReplay.run(assertHeld, run);
        assertHeld();
    } catch (error) {
        failure = error;
    } finally {
        if (!child.stdin.destroyed) {
            releasing = acquired && child.exitCode === null && child.signalCode === null;
            child.stdin.end(releasing
                ? "select pg_catalog.pg_advisory_unlock(1129740097,2048);\n\\q\n"
                : undefined);
        }
        const code = await closed;
        if (!failure && (code !== 0 || !released || inputError))
            failure = new Error(stderr() || "Migration lock ended without confirming release", {cause: inputError});
    }
    if (failure) throw failure;
    return result;
}

/** Replay the exact checked-in migration set once in a uniquely owned disposable template. */
export async function prepareTestDatabaseTemplate({
                                                      container,
                                                      template,
                                                      execute,
                                                  }) {
    const name = ownedTemplate(template);
    if (
        !/^supabase_db_luminovia-portal-test(?:-[a-zA-Z0-9_-]+)?$/.test(container)
    )
        throw new Error(
            "Only an owned isolated portal test database is permitted.",
        );
    const sql = execute ?? containerSql(container, "postgres");
    try {
        await initializeDatabase(
            name,
            sql,
            undefined,
            "template0",
            execute ? null : container,
        );
    } catch (error) {
        try {
            await sql(`drop database if exists ${name} with (force)`);
        } catch {
            /* The owned QA stack cleanup remains responsible after a lost engine. */
        }
        throw error;
    }
    return name;
}

/** Drop only the unpredictable template name inside this run's owned QA container. */
export async function dropTestDatabaseTemplate({
                                                   container,
                                                   template,
                                                   execute,
                                               }) {
    const name = ownedTemplate(template);
    if (
        !/^supabase_db_luminovia-portal-test(?:-[a-zA-Z0-9_-]+)?$/.test(container)
    )
        throw new Error(
            "Only an owned isolated portal test database is permitted.",
        );
    const sql = execute ?? containerSql(container, "postgres");
    await sql(`drop database if exists ${name} with (force)`);
}

/** Provides SQL and an isolated execution scope for a disposable database. */
export function testDatabase(prefix, {migrationsThrough, verbose = true} = {}) {
    if (
        migrationsThrough !== undefined &&
        (typeof migrationsThrough !== "string" ||
            !/^\d{14}$/.test(migrationsThrough))
    )
        throw new Error("A migration ceiling must be an exact 14-digit version.");
    const container =
        process.env.PORTAL_DB_CONTAINER ?? "supabase_db_luminovia-portal";
    if (
        !/^supabase_db_luminovia-portal(?:-test(?:-[a-zA-Z0-9_-]+)?)?$/.test(
            container,
        )
    )
        throw new Error("Only an owned local portal test database is permitted.");
    if (!/^[a-z_]+$/.test(prefix))
        throw new Error("Safe test database prefix required");
    // PostgreSQL permits 63 identifier bytes. Keep all 32 random ASCII digits.
    const database = `${prefix.slice(0, 30)}_${randomUUID().replaceAll("-", "")}`;
    const sql = containerSql(container, database, {verbose});
    /** Executes the check as a specific identity so administrative fixture privileges cannot mask the tested access. */
    const actor = (id, text, aal = "aal1") =>
        sql(
            `begin;set local role authenticated;set local request.jwt.claims=${quoteSql(JSON.stringify({sub: id, aal, role: "authenticated"}))};${text};commit;`,
        );
    const fixture = {sql, actor, database, container};
    return {
        ...fixture,
        async run(check) {
            try {
                const template =
                    migrationsThrough === undefined && process.env.PORTAL_TEST_DB_TEMPLATE
                        ? ownedTemplate(process.env.PORTAL_TEST_DB_TEMPLATE)
                        : undefined;
                if (template)
                    await sql(`create database ${database} template ${template}`, "postgres");
                else
                    await initializeDatabase(database, sql, migrationsThrough, "template0", container);
                return await check(fixture);
            } finally {
                await sql(`drop database if exists ${database} with (force)`, "postgres");
            }
        },
    };
}

/** Creates a random migrated database and drops it even when assertions fail. */
export async function withTestDatabase(prefix, run, options) {
    return testDatabase(prefix, options).run(run);
}
