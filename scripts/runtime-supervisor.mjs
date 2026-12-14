/**
 * Owns the local service group and records its confirmed lifecycle.
 * Migrations, Edge and Vite start in order and stop without resetting persistent data.
 */
import {withMigrationWorkspace} from "./migration-history.mjs";
import {spawn} from "node:child_process";
import {appendFileSync} from "node:fs";
import {join} from "node:path";
import {cleanEnvironment, command, localEdgeOrigins, migrationDigest, privateDirectory, privateWrite, projectConfig, readEnvFile, redact, root, runtimeDir, runtimeVersion, supabase, waitForHttp, writeState,} from "./runtime-lib.mjs";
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

try {
    // The CLI stack always boots the legacy database and Edge workers.
    // Never let a storage-only host apply those migrations or schedules.
    if ((process.env.PORTAL_RUST_STORAGE_ONLY ?? "0") !== "0")
        throw new Error("This local Supabase launcher requires legacy mode. Use the native host with Rust workers for storage-only mode.");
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
    await command("docker", [
        "exec", `supabase_db_${config.id}`, "psql", "-X", "-qAt", "-U", "supabase_admin",
        "-d", "postgres", "-v", "ON_ERROR_STOP=1", "-c",
        `do $publication$
begin
  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('luminovia:publication-cutover',0));
  if pg_catalog.to_regnamespace('portal_publication') is not null then
    if not exists (select from pg_catalog.pg_roles where rolname=current_user and rolsuper)
       or not exists (select from portal_publication.schedule where family='course')
       or not exists (select from portal_publication.schedule where family='job') then
      raise exception 'Unexpected publication control state';
    end if;
    if exists (select from portal_publication.schedule where enabled) then
      if exists (select from portal_publication.schedule where not enabled)
         or exists (select from portal_publication.legacy) then
        raise exception 'Conflicting publication schedules';
      end if;
      return;
    end if;
  end if;
  perform private.ensure_course_curriculum_schedule();
  perform private.ensure_job_publication_schedule();
end;
$publication$;`,
        // The maintenance installer leaves all four rows disabled. Serialize the
        // legacy bootstrap with an operator switching ownership of retention.
        "-c", `do $retention$
begin
  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('luminovia:retention-cutover',0));
  if pg_catalog.to_regnamespace('maintenance') is not null then
    if not exists (select from pg_catalog.pg_roles where rolname=current_user and rolsuper)
       or exists (select from maintenance.schedule
         where job not in ('administration-activity','chat','login-attempt','company-course-webhook'))
       or exists (select from (values ('administration-activity'),('chat'),('login-attempt'),('company-course-webhook')) j(name)
         where not exists (select from maintenance.schedule s where s.job=j.name)) then
      raise exception 'Unexpected retention control state';
    end if;
    if exists (select from maintenance.schedule where enabled) then
      if exists (select from maintenance.schedule where not enabled)
         or exists (select from maintenance.legacy) then
        raise exception 'Conflicting retention schedules';
      end if;
      return;
    end if;
  end if;
  perform private.ensure_administration_activity_schedule();
  perform private.ensure_chat_retention_schedule();
  perform private.ensure_login_attempt_retention_schedule();
  perform private.ensure_company_course_webhook_retention_schedule();
end;
$retention$;`,
    ], {quiet: true, log, timeoutMs: 10000, signal});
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
        const {ensurePreviewAdmin} = await import("./local-preview-admin.mjs");
        signal.throwIfAborted();
        await ensurePreviewAdmin(root);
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
