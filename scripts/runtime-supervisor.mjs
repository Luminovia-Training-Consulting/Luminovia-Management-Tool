/**
 * Owns the local service group and records its confirmed lifecycle.
 * Migrations, Edge and Vite start in order and stop without resetting persistent data.
 */
import {withMigrationWorkspace} from "./migration-history.mjs";
import {spawn} from "node:child_process";
import {appendFileSync} from "node:fs";
import {join} from "node:path";
import {cleanEnvironment, command, localEdgeOrigins, migrationDigest, privateDirectory, privateWrite, projectConfig, readEnvFile, redact, requireLegacyStartup, root, runtimeDir, runtimeVersion, supabase, waitForHttp, writeState,} from "./runtime-lib.mjs";
import {assertLocalPortalPortAvailable, assertNoRunningProject, ensureLoopbackNetwork, removeLoopbackNetwork, stackNeedsNetworkMigration, verifyLoopbackBindings,} from "./runtime-network.mjs";
import {ensureLocalAccounts} from "./local-bootstrap.mjs";

const session = process.argv[2];
if (!/^[a-f0-9-]{36}$/.test(session ?? ""))
    throw new Error("Invalid supervisor session.");
privateDirectory();
const config = projectConfig();
const logPath = join(runtimeDir, "runtime.log");
privateWrite(logPath, "");
/** Writes only redacted runtime output into the private log file. */
const log = (text) => appendFileSync(logPath, redact(text), {mode: 0o600});
const startedAt = new Date().toISOString();
let phase = "starting";
let stopping = false;
let stackTouched = false;
let migrations;
let network;
const children = new Set();
const startup = new AbortController();
const startupFinished = Promise.withResolvers();
const signal = startup.signal;
/** Binds every state record to supervisor PID, session and startup time. */
const state = (extra) =>
    writeState({
        pid: process.pid,
        session,
        startedAt,
        phase,
        migrations,
        runtimeVersion,
        network,
        projectId: config.id,
        url: config.site,
        ...extra,
    });

/** Persists the current startup stage so CLI status and private diagnostics show the same progress. */
function stage(message) {
    signal.throwIfAborted();
    log(message + "\n");
    state({message});
}

/** Stops owned children/services through their cleanup path, then writes the terminal state. */
async function stop(exitCode = 0, failureMessage) {
    if (stopping) return;
    stopping = true;
    startup.abort();
    phase = "stopping";
    state({message: "Stopping local services while preserving data."});
    const closing = [...children].map(({pid, closed}) => {
        const kill = (signal) => {
            if (!pid) return;
            try {
                process.kill(-pid, signal);
            } catch {
                /* exited */
            }
        };
        kill("SIGTERM");
        const force = setTimeout(() => kill("SIGKILL"), 5000);
        return closed.finally(() => clearTimeout(force));
    });
    // Startup commands can otherwise recreate services while Docker cleanup runs.
    await startupFinished.promise;
    await Promise.all(closing);
    try {
        if (stackTouched)
            await supabase(["stop", "--project-id", config.id], {
                quiet: true,
                log,
                timeoutMs: 120000,
            });
    } catch (error) {
        log(error.message + "\n");
        exitCode = 1;
    }
    try {
        if (network) await removeLoopbackNetwork(config.id);
    } catch (error) {
        log(error.message + "\n");
        exitCode = 1;
    }
    phase = exitCode ? "failed" : "stopped";
    state({
        message: exitCode
            ? failureMessage ?? "Startup or shutdown failed; check the private runtime log."
            : "Stopped. Database, Auth and Storage are preserved.",
    });
    process.exit(exitCode);
}

process.on("SIGTERM", () => void stop());
process.on("SIGINT", () => void stop());

/** Starts a supervisor-owned background process and routes its output into the redacted log. */
function background(file, args, env) {
    const child = spawn(file, args, {
        cwd: root,
        env,
        stdio: ["ignore", "pipe", "pipe"],
        detached: true,
    });
    const worker = {
        pid: child.pid,
        closed: new Promise((resolve) => child.once("close", resolve)),
    };
    children.add(worker);
    void worker.closed.then(() => children.delete(worker));
    child.stdout.on("data", (data) => log(data.toString()));
    child.stderr.on("data", (data) => log(data.toString()));
    child.on("error", (error) => {
        log(error.message + "\n");
        void stop(1);
    });
    child.on("exit", (code) => {
        if (!stopping) {
            log(`Service ${args[0]} exited unexpectedly (${code}).\n`);
            void stop(1);
        }
    });
    return child;
}

// Only the two static, legacy bootstrap plans below reach psql. No
// request, environment or command-line value becomes an SQL identifier.
function legacySchedules() {
    const plan = (name, schema, key, slots, calls) => String.raw`
begin;
set local search_path=pg_catalog;
select pg_advisory_xact_lock(hashtextextended('luminovia:${name}-cutover',0));
\set legacy on
select to_regnamespace('${schema}') is not null as managed \gset
\if :managed
  -- With ON_ERROR_STOP a zero-row gset aborts this transaction.
  with expected(slot) as (values ${slots})
  select not exists(select from ${schema}.schedule where enabled) as legacy
  where exists(select from pg_roles where rolname=current_user and rolsuper)
    and not exists(select from ${schema}.schedule s where not exists(select from expected e where s.${key}=e.slot))
    and not exists(select from expected e where not exists(select from ${schema}.schedule s where s.${key}=e.slot)) \gset
  \if :legacy
  \else
    select true as native_owner where not exists(select from ${schema}.schedule where not enabled)
      and not exists(select from ${schema}.legacy) \gset
  \endif
\endif
\if :legacy
${calls}
\endif
commit;
`;
    return plan("publication", "portal_publication", "family", "('course'),('job')",
        `select private.ensure_course_curriculum_schedule();
select private.ensure_job_publication_schedule();`) +
        plan("retention", "maintenance", "job",
            "('administration-activity'),('chat'),('login-attempt'),('company-course-webhook')",
            `select private.ensure_administration_activity_schedule();
select private.ensure_chat_retention_schedule();
select private.ensure_login_attempt_retention_schedule();
select private.ensure_company_course_webhook_retention_schedule();`);
}

try {
    requireLegacyStartup();
    state({message: "Starting local Supabase services …"});
    await assertLocalPortalPortAvailable(config.site);
    await assertNoRunningProject(config.id);
    stage("Starting PostgreSQL, Auth, Storage, Realtime and local Mailpit …");
    migrations = migrationDigest();
    network = await ensureLoopbackNetwork(config.id);
    if (await stackNeedsNetworkMigration(config.id)) {
        stage(
            "Switching existing local services to loopback binding while preserving data …",
        );
        await supabase(["stop", "--project-id", config.id], {
            quiet: true,
            log,
            timeoutMs: 120000,
            signal,
        });
        network = await ensureLoopbackNetwork(config.id);
    }
    stackTouched = true;
    await withMigrationWorkspace(root, runtimeDir, async (cwd) => {
        if (migrationDigest(cwd) !== migrations)
            throw new Error("Migration sources changed during startup.");
        await supabase(
            [
                "start",
                "--network-id",
                network,
                "--exclude",
                "studio,postgres-meta,edge-runtime,logflare,vector,imgproxy,supavisor",
            ],
            {cwd, quiet: true, log, timeoutMs: 300000, signal},
        );
        await verifyLoopbackBindings(config.id);
        stage("Applying new local migrations without resetting data …");
        await supabase(["db", "push", "--yes"], {cwd, quiet: true, log, signal});
    });
    // Locked, legacy-only bootstrap. Each schedule family must have a
    // single owner. The same ownership check protects the self-hosted probe.
    await command("docker", [
        "exec", "-i", `supabase_db_${config.id}`, "psql", "-X", "-qAt", "-U", "supabase_admin",
        "-d", "postgres", "-v", "ON_ERROR_STOP=1", "-f", "-",
    ], {
        quiet: true, log, timeoutMs: 10000, signal,
        input: legacySchedules(),
    });
    await command(process.execPath, ["scripts/local-env.mjs"], {
        quiet: true,
        log,
        signal,
    });
    const local = readEnvFile(join(root, ".env.test.local"));
    await ensureLocalAccounts({
        apiUrl: local.SUPABASE_URL,
        serviceRoleKey: local.SUPABASE_SERVICE_ROLE_KEY,
        projectId: config.id,
        markerPath: join(runtimeDir, "bootstrap.json"),
        request: (url, options) => fetch(url, {
            ...options,
            signal: AbortSignal.any([signal, AbortSignal.timeout(15000)]),
        }),
        seed: () =>
            command(process.execPath, ["scripts/local-seed.mjs"], {
                quiet: true,
                log,
                signal,
            }),
        log: stage,
    });
    if (/^luminovia-portal-github-[a-f0-9]{12}$/.test(config.id ?? "")) {
        await command(
            "cargo",
            [
                "run",
                "--quiet",
                "--locked",
                "--manifest-path",
                "backend/Cargo.toml",
                "--features",
                "finance-db",
                "--bin",
                "luminovia-ops",
                "--",
                "--local-preview-admin",
            ],
            {quiet: true, log, signal},
        );
    }
    signal.throwIfAborted();
    const origin = config.site;
    const extra = readEnvFile(join(runtimeDir, "services.env"));
    // Only the opt-in LTI settings flow to the worker; never add them to browser or status state.
    const localLti = readEnvFile(join(runtimeDir, "lti.env"));
    privateWrite(
        join(runtimeDir, "functions.env"),
        Object.entries({
            ...extra,
            ...(localLti.LTI_PLATFORM_ISSUER && localLti.LTI_PLATFORM_RSA_PRIVATE_JWK ? {
                LTI_PLATFORM_ISSUER: localLti.LTI_PLATFORM_ISSUER,
                LTI_PLATFORM_RSA_PRIVATE_JWK: localLti.LTI_PLATFORM_RSA_PRIVATE_JWK,
                ...(localLti.LTI_PLATFORM_SERVICE_URL ? {
                    LTI_PLATFORM_SERVICE_URL: localLti.LTI_PLATFORM_SERVICE_URL,
                } : {}),
            } : {}),
            PORTAL_INVITES_ENABLED: "true",
            PORTAL_ALLOWED_ORIGINS: localEdgeOrigins(config).join(","),
            PORTAL_APP_ORIGIN: origin,
        })
            .map(([k, v]) => `${k}=${v}`)
            .join("\n") + "\n",
    );
    stage("Starting local Edge Functions …");
    background(
        join(root, "node_modules/.bin/supabase"),
        [
            "functions",
            "serve",
            "--network-id",
            network,
            "--env-file",
            join(runtimeDir, "functions.env"),
        ],
        cleanEnvironment(),
    );
    await command(process.execPath, ["scripts/local-functions-ready.mjs"], {
        quiet: true,
        log,
        env: cleanEnvironment({PORTAL_APP_ORIGIN: origin}),
        signal,
    });
    await verifyLoopbackBindings(config.id, {edge: true});
    stage("Starting React/Vite …");
    const publicEnv = readEnvFile(join(root, ".env.local"));
    background(
        join(root, "node_modules/.bin/vite"),
        ["--host", "127.0.0.1", "--port", new URL(origin).port, "--strictPort"],
        cleanEnvironment({
            ...publicEnv,
            ...(/^luminovia-portal(?:-test-[a-f0-9]{8})?$/.test(config.id)
                ? {PORTAL_LOCAL_RESET_SUPERVISOR: session}
                : {}),
        }),
    );
    await waitForHttp(`${origin}/login`, {signal});
    signal.throwIfAborted();
    phase = "ready";
    state({
        message: "Ready. Changes are stored persistently in local Docker volumes.",
    });
} catch (error) {
    if (!stopping) {
        log(`ERROR: ${error.message}\n`);
        const actionable = ["PORTAL_BIND_FAILED", "PORTAL_PROJECT_RUNNING"].includes(error.code);
        void stop(1, actionable ? error.message : undefined);
    }
} finally {
    startupFinished.resolve();
}
