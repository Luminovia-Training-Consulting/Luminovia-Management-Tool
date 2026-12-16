/**
 * Native compatibility check of the full selfhost stack in an owned Compose project. Preserve test data across the image switch and exercise Auth/API/Storage rather than only startup or YAML.
 */
import assert from "node:assert/strict";
import {spawn} from "node:child_process";
import {createHash, randomBytes} from "node:crypto";
import {closeSync, constants, copyFileSync, existsSync, fstatSync, fsyncSync, ftruncateSync, lstatSync, mkdirSync, mkdtempSync, openSync, readdirSync, readFileSync, rmSync, statfsSync, symlinkSync, writeFileSync, writeSync,} from "node:fs";
import {tmpdir, totalmem} from "node:os";
import {createServer} from "node:net";
import {request as httpsRequest} from "node:https";
import {dirname, isAbsolute, join, relative, resolve} from "node:path";
import {fileURLToPath} from "node:url";
import {createConfiguration} from "../../../scripts/testing/fixtures/native-selfhost-env.mjs";
import {assertLocalDocker, cleanEnvironment,} from "../../../scripts/runtime-lib.mjs";
import {requireReplayMode} from "../../../scripts/migration-history.mjs";
import {maintenanceInventory} from "./daily-updates.mjs";
import {migrationTransaction} from "../../../scripts/migration-transaction.mjs";

export const ownershipLabel = "org.luminovia.candidate";
const root = resolve(import.meta.dirname, "../../..");
const expectedServices = [
    "api-gw",
    "auth",
    "db",
    "functions",
    "mail-relay",
    "mailpit",
    "realtime",
    "rest",
    "storage",
    "web",
].sort();
const immutable = /^[A-Za-z0-9./_-]+(?::[A-Za-z0-9._-]+)?@sha256:[a-f0-9]{64}$/;
// Match the hosted Python updater. Keep the original SQL in the history row.
const migrationLockTimeoutMs = 5_000;
const migrationStatementTimeoutMs = 180_000;
const migrationTransactionTimeoutMs = 240_000;
const migrationBatchTimeoutMs = 900_000;
const migrationReserveBytes = 2n * 1024n ** 3n;

// The archived scanner predates the candidate and its bundled databases expire.
// This official amd64 image bundles signed daily definitions 28196 (2026-11-29).
const legacyClamAvAmd64Image =
    "clamav/clamav@sha256:cc5dfc094ba3afcec914ce00a860e9263d24ac6625131fc69c943cdd2bae5f56";

export function changedRuntimeServices(previous, candidate) {
    const names = new Set([...Object.keys(previous), ...Object.keys(candidate)]);
    return [...names]
        .filter((name) => previous[name] !== candidate[name])
        .sort();
}

/** Apply the existing candidate secret boundary before any diagnostic slicing. */
function redactCandidateDiagnostic(value, secrets) {
    let output = String(value);
    for (const secret of secrets)
        if (secret.length >= 8) output = output.replaceAll(secret, "[redacted]");
    return output
        .replace(
            /\beyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\b/g,
            "[redacted JWT]",
        )
        .replace(/\bsb_(?:secret|publishable)_[A-Za-z0-9_-]+\b/g, "[redacted key]");
}

/** Keep a few sanitized PostgreSQL crash signals before later recovery errors.
 * Never publish the original LOG line: it can contain query or account data. */
export function candidateServiceDiagnostics(service, logs, secrets) {
    const lines = redactCandidateDiagnostic(logs, secrets).split("\n");
    const crash =
        /\bLOG:\s+server process \(PID \d+\) was terminated by signal (\d{1,3})(?::|$)/i;
    const signals =
        service === "db"
            ? lines
                .flatMap((line) => {
                    const match = line.match(crash);
                    return match
                        ? [`PostgreSQL server process terminated by signal ${match[1]}`]
                        : [];
                })
                .slice(-4)
            : [];
    const severity = service === "db"
        ? /(?:^|\s)(?:ERROR|FATAL|PANIC):\s/
        : /\b(error|fatal|panic|warning)\b/i;
    const errors = lines
        .filter(
            (line) => !crash.test(line) && severity.test(line) &&
                (service !== "db" || !/\b(?:LOG|DETAIL|STATEMENT):\s/.test(line)),
        )
        .slice(-(20 - signals.length))
        .map((line) => line.slice(0, 500));
    return [...signals, ...errors];
}

/** Adjust only the in-memory Compose command for the owned verification database. */
export function candidateDatabaseCommand(command) {
    if (!Array.isArray(command) || command[0] !== "postgres") return command;
    return command.map((argument, index) =>
        argument === "log_min_messages=fatal" && command[index - 1] === "-c"
            ? "log_min_messages=log"
            : argument,
    );
}

/** Leave room for concurrent Auth, claims and retained-data probes in the disposable stack. */
export function candidateDatabaseOptions(database) {
    const options = {...database, command: candidateDatabaseCommand(database.command)};
    // Compose's JSON config may encode the normalized byte count as a string.
    const configured = database.mem_limit;
    const bytes = typeof configured === "string" && /^[1-9][0-9]*$/.test(configured)
        ? Number(configured)
        : configured;
    // The full native matrix reached the previous 640 MiB cgroup cap
    // while Auth, REST and cleanup still had simultaneous connections.
    const candidateMinimum = 1024 ** 3;
    if (Number.isSafeInteger(bytes) && bytes > 0 && bytes < candidateMinimum)
        options.mem_limit = candidateMinimum;
    return options;
}

/** Docker inspect and cgroup counters are enough to separate a memory kill
 * from other failure signals without printing process, query or container details. */
export function candidateDatabaseMemoryDiagnostics(inspection, cgroupEvents) {
    const counters = Object.fromEntries(
        [...cgroupEvents.matchAll(/^(oom|oom_kill) (0|[1-9][0-9]{0,14})$/gm)]
            .map(([, label, value]) => [label, Number(value)]),
    );
    const limit = inspection.HostConfig?.Memory;
    return {
        containerOomKilled: inspection.State?.OOMKilled === true,
        ...(Number.isSafeInteger(limit) && limit > 0 ? {limitBytes: limit} : {}),
        ...counters,
    };
}

/** Emit only bounded, enumerated health signals from an owned Compose service.
 * Docker probe output and configuration can contain credentials or customer data. */
export function candidateContainerHealthDiagnostics(service, inspection) {
    assert(
        ["mail-relay", "realtime", "storage"].includes(service),
        "Unsupported health diagnostic service.",
    );
    const health = inspection.State?.Health;
    const allowedStatuses = new Set(["healthy", "unhealthy", "starting", "none"]);
    const status = health?.Status;
    const probeExitCodes = Array.isArray(health?.Log)
        ? health.Log.slice(-5)
            .map((result) => result?.ExitCode)
            .filter((code) => Number.isSafeInteger(code))
        : [];
    return {
        healthStatus: allowedStatuses.has(status) ? status : "unknown",
        probeExitCodes,
        oomKilled: inspection.State?.OOMKilled === true,
    };
}

/** Preserve the primary failure and final cleanup context within the same
 * bounded diagnostic budget. Registered secrets/JWTs/keys are removed first;
 * truncating raw credentials could otherwise leave an unredactable fragment. */
export function candidateCommandFailure(file, errors, output, secrets) {
    const context = redactCandidateDiagnostic(errors + "\n" + output, secrets);
    const marker = "\n[... diagnostic middle omitted ...]\n";
    const excerpt =
        context.length <= 12000
            ? context
            : context.slice(0, 8000) +
            marker +
            context.slice(-(4000 - marker.length));
    return (
        "Candidate operation failed: " +
        redactCandidateDiagnostic(file, secrets) +
        " " +
        excerpt
    );
}

// Compute a stable SHA-256 digest for the source/artifact comparison.
const hash = (data) => createHash("sha256").update(data).digest("hex");

/** Build the owned one-day loopback HTTPS leaf and private-key arguments.
 * Explicit CA:FALSE keeps the same trusted fixture valid in OpenSSL and rustls;
 * trusting this self-signed leaf never disables certificate/hostname checking. */
export function candidateCertificateArguments(directory) {
    return [
        "req",
        "-x509",
        "-newkey",
        "ec",
        "-pkeyopt",
        "ec_paramgen_curve:P-256",
        "-nodes",
        "-days",
        "1",
        "-subj",
        "/CN=Luminovia Candidate",
        "-addext",
        "subjectAltName=IP:127.0.0.1",
        // This is the HTTPS server leaf, not a certificate authority. rustls
        // rejects a CA:TRUE end entity even when Node/OpenSSL trusts the file.
        "-addext",
        "basicConstraints=critical,CA:FALSE",
        "-keyout",
        join(directory, "key.pem"),
        "-out",
        join(directory, "cert.pem"),
    ];
}

// Verify project name, ports, mounts and private configuration before starting the isolated candidate.
export function assertCandidateConfiguration(
    configuration,
    scope,
    {archivedBaseline = false} = {},
) {
    assert.match(scope.project, /^luminovia-portal-test-[a-f0-9]{24}$/);
    assert.equal(scope.network, scope.project + "-backend");
    assert(isAbsolute(scope.directory));
    const actualServices = Object.keys(configuration.services).sort();
    const serviceNames = expectedServices.filter(
        (name) => !archivedBaseline || name !== "mail-relay" || actualServices.includes(name),
    );
    if (archivedBaseline && actualServices.includes("clamav"))
        serviceNames.push("clamav");
    serviceNames.sort();
    assert.deepEqual(actualServices, serviceNames);
    assert.deepEqual(Object.keys(configuration.networks), ["backend"]);
    assert.equal(configuration.networks.backend.name, scope.network);
    for (const [name, service] of Object.entries(configuration.services)) {
        assert(
            immutable.test(service.image),
            "Candidate images must be immutable.",
        );
        assert.equal(service.labels[ownershipLabel], scope.project);
        assert(!service.privileged && !service.pid);
        if (name === "mail-relay" && service.network_mode === "service:auth")
            assert(!service.networks);
        else {
            assert(!service.network_mode);
            assert.deepEqual(Object.keys(service.networks), ["backend"]);
        }
        for (const port of service.ports ?? []) {
            assert.equal(
                port.host_ip,
                "127.0.0.1",
                "Candidate ports must stay loopback-only.",
            );
            assert(Number(port.published) > 1024);
        }
        for (const volume of service.volumes ?? []) {
            if (volume.type === "bind") {
                const path = relative(scope.directory, volume.source);
                assert(
                    path && !path.startsWith("..") && !isAbsolute(path),
                    "A bind escapes candidate scratch.",
                );
                assert(!volume.source.includes("docker.sock"));
            } else {
                assert.equal(volume.type, "volume");
                assert(configuration.volumes[volume.source]);
            }
        }
    }
    assert.equal(configuration.services.web.ports.length, 3);
    for (const name of serviceNames.filter((name) => name !== "web"))
        assert.equal(configuration.services[name].ports?.length ?? 0, 0);
    for (const volume of Object.values(configuration.volumes)) {
        assert(volume.name.startsWith(scope.project + "_"));
        assert.equal(volume.labels[ownershipLabel], scope.project);
        assert(!volume.external);
    }
    const candidateRelay = configuration.services["mail-relay"];
    const candidateAuth = configuration.services.auth.environment;
    if (candidateRelay?.network_mode === "service:auth") {
        assert.equal(candidateAuth.GOTRUE_SMTP_HOST, "127.0.0.1");
        assert.equal(candidateAuth.GOTRUE_SMTP_PORT, "2525");
        assert.equal(candidateRelay.environment.PORTAL_MAIL_RELAY_CAPTURE_PENDING, "true");
        assert(candidateAuth.GOTRUE_SMTP_USER && candidateAuth.GOTRUE_SMTP_PASS);
        assert(candidateAuth.GOTRUE_SMTP_USER === candidateRelay.environment.PORTAL_MAIL_RELAY_USERNAME);
        assert(candidateAuth.GOTRUE_SMTP_PASS === candidateRelay.environment.PORTAL_MAIL_RELAY_PASSWORD);
    } else {
        assert.equal(candidateAuth.GOTRUE_SMTP_HOST, "mailpit");
    }
    assert.equal(
        configuration.services.mailpit.environment.MP_SMTP_AUTH_ACCEPT_ANY,
        "true",
    );
    if (candidateRelay) {
        assert.equal(candidateRelay.read_only, true);
        assert.equal(candidateRelay.user, "10001:10001");
        assert.deepEqual(candidateRelay.cap_drop, ["ALL"]);
        assert.equal(
            candidateRelay.environment.PORTAL_MAIL_RELAY_API_URL,
            "http://api-gw:8000/rest/v1",
        );
        assert(candidateRelay.environment.PORTAL_MAIL_RELAY_SERVICE_KEY);
    }
    assert.equal(
        configuration.services.db.container_name,
        "supabase_db_" + scope.project,
    );
}

// Keep source history byte-exact and exercise the server-side limits used on the VPS.
export function migrationWithHistory(filename, source, transactionTimeoutMs = migrationTransactionTimeoutMs) {
    assert(
        Number.isInteger(transactionTimeoutMs) && transactionTimeoutMs > 0 && transactionTimeoutMs <= migrationTransactionTimeoutMs,
        "Invalid migration transaction budget.",
    );
    assert.match(filename, /^\d{14}_[a-z0-9_]+\.sql$/);
    // Keep the original bytes in the ledger while replaying pinned historical SQL
    // inside the same transaction as its history entry.
    const command = migrationTransaction(filename, source);
    const begin = /^\s*(?:--[^\n]*\n\s*)*begin(?:\s+transaction)?\s*;/i;
    assert(
        begin.test(command) && /commit;\s*$/i.test(command),
        `Migration requires a transaction envelope: ${filename}`,
    );
    const version = filename.slice(0, 14),
        name = filename.slice(15, -4);
    const delimiter = "$candidate_history_" + version + "$";
    assert(!source.includes(delimiter));
    const record = `INSERT INTO supabase_migrations.schema_migrations(version,name,statements) VALUES ('${version}','${name}',ARRAY[${delimiter}${source}${delimiter}]);\n`;
    const limits = [
        `SET LOCAL lock_timeout = ${migrationLockTimeoutMs};`,
        `SET LOCAL statement_timeout = ${Math.min(migrationStatementTimeoutMs, transactionTimeoutMs)};`,
        `SET LOCAL transaction_timeout = ${transactionTimeoutMs};`,
        "SELECT pg_advisory_xact_lock(hashtext('luminovia.schema_migrations'));",
    ].join("\n");
    return command.replace(/commit;\s*$/i, () => record + "COMMIT;\n")
        .replace(begin, (opening) => opening + "\n" + limits + "\n");
}

// Copy allowed source files without private data or unrelated checkout artifacts.
function copySource(source, target, exclude) {
    const info = lstatSync(source);
    assert(!info.isSymbolicLink(), "Candidate source symlinks are refused.");
    if (info.isDirectory()) {
        mkdirSync(target, {recursive: true, mode: 0o755});
        for (const entry of readdirSync(source)) {
            if (
                (exclude && join(source, entry) === exclude) ||
                entry.startsWith(".env") ||
                [".local", ".git", "private", "node_modules"].includes(entry)
            )
                continue;
            copySource(join(source, entry), join(target, entry), exclude);
        }
    } else {
        assert(info.isFile());
        copyFileSync(source, target);
    }
}

// Create an owned candidate tree from actual source for the native probe.
export function stageCandidateSource(sourceRoot, scratch) {
    requireReplayMode();
    for (const item of [
        "scripts",
        // API fixtures import the production response contract and its schemas.
        "src",
        "supabase/functions",
        "supabase/templates",
        "deploy/hostinger/selfhost",
        "deploy/hostinger/supabase/upstream/volumes",
    ]) {
        rmSync(join(scratch, item), {recursive: true, force: true});
        copySource(join(sourceRoot, item), join(scratch, item),
            join(sourceRoot, "scripts/revamp/migration-history/target"));
    }
    // Current API fixtures import Rust contract JSON. Older releases may
    // own neither contract, so never inherit one from a previous phase.
    const contracts = "backend/src/contracts";
    rmSync(join(scratch, contracts), {recursive: true, force: true});
    for (const name of ["accounts.json", "portal.json"]) {
        const source = join(sourceRoot, contracts, name);
        if (!existsSync(source)) continue;
        assert(lstatSync(source).isFile(), "Invalid API contract source.");
        mkdirSync(join(scratch, contracts), {recursive: true});
        copyFileSync(source, join(scratch, contracts, name));
    }
    const directory = join(scratch, "supabase/migrations");
    rmSync(directory, {recursive: true, force: true});
    const inventory = maintenanceInventory(sourceRoot, directory);
    // Public versioned fixture/catalogue data belongs to the matching source
    // phase. An older baseline may have no data directory at all.
    rmSync(join(scratch, "data"), {recursive: true, force: true});
    if (existsSync(join(sourceRoot, "data")))
        copySource(join(sourceRoot, "data"), join(scratch, "data"));
    mkdirSync(join(scratch, "deploy/hostinger"), {recursive: true});
    for (const name of ["compose.yml", "Caddyfile"])
        copyFileSync(
            join(sourceRoot, "deploy/hostinger", name),
            join(scratch, "deploy/hostinger", name),
        );
    const legacyScannerConfig = join(sourceRoot, "deploy/hostinger/clamd.conf");
    const stagedScannerConfig = join(scratch, "deploy/hostinger/clamd.conf");
    if (existsSync(legacyScannerConfig))
        copySource(legacyScannerConfig, stagedScannerConfig);
    else rmSync(stagedScannerConfig, {force: true});
    return inventory;
}

// Discover the candidate's actual API check programs.
export function candidateApiSuites(sourceRoot) {
    const scripts = join(sourceRoot, "scripts");
    return [
        ...readdirSync(scripts)
            .filter((name) => name.endsWith("-api-check.mjs"))
            .sort(),
        "local-invite-check.mjs",
    ].map((name) => {
        assert(lstatSync(join(scripts, name)).isFile());
        return name;
    });
}

// Adapt only the fixture's explicit isolated project/port contract.
export function adaptCandidateApiFixture(source, {project, apiPort, recoveryPorts}) {
    assert.match(project, /^luminovia-portal-test-[a-f0-9]{24}$/);
    assert(Number.isInteger(apiPort) && apiPort > 1024 && apiPort <= 65535);
    let bindRecoveryEndpoints = "";
    if (recoveryPorts) {
        assert.equal(
            [...source.matchAll(/^[ \t]*const recoveryEndpoints = \{/gm)].length,
            1,
            "Unknown API fixture recovery endpoint boundary.",
        );
        const {mail, public: web} = recoveryPorts;
        const ports = [apiPort, mail, web];
        assert(ports.every((port) => Number.isInteger(port) && port > 1024 && port <= 65535));
        assert.equal(new Set(ports).size, ports.length);
        const appOrigin = "https://127.0.0.1:" + web;
        const endpoints = {
            appOrigin,
            mailpitOrigin: "https://127.0.0.1:" + mail,
            confirmationUrl: appOrigin + "/backend/auth/v1/verify",
        };
        bindRecoveryEndpoints = "  Object.assign(recoveryEndpoints, " + JSON.stringify(endpoints) + ");\n";
    }
    // Baseline and candidate source may use different indentation. Require a
    // single exact assertion and client boundary independent of whitespace.
    const port = /^([ \t]*assert\.equal\(\s*new URL\(url\)\.port,\s*)"55321"(\s*,\s*"Dedicated canonical API port required\."\s*,?\s*\);)/gm;
    const client = /^[ \t]*const make = \(key\) =>/gm;
    assert.equal([...source.matchAll(port)].length, 1, "Unknown API fixture port guard.");
    assert.equal([...source.matchAll(client)].length, 1, "Unknown API fixture boundary.");
    // This scratch-only adapter preserves the original loopback/test guards and
    // binds the random port to this exact labelled project before any API client.
    const identity = `  assert.equal(project, ${JSON.stringify(project)}, "Candidate fixture project mismatch.");
  assert.equal(process.env.PORTAL_CANDIDATE_OWNER, project);
  assert.equal(new URL(url).origin, ${JSON.stringify("https://127.0.0.1:" + apiPort)}, "Candidate fixture API mismatch.");
  const { execFileSync } = await import("node:child_process");
  const labels = JSON.parse(execFileSync("docker", ["inspect", "--format", "{{json .Config.Labels}}", "supabase_db_" + project], { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 10000 }));
  assert.equal(labels[${JSON.stringify(ownershipLabel)}], project, "Candidate fixture database ownership mismatch.");
${bindRecoveryEndpoints}`;
    return source
        .replace(port, (_, before, after) => before + JSON.stringify(String(apiPort)) + after)
        .replace(client, (boundary) => identity + boundary);
}

/** Adapt an optional staged fixture through pinned directories and its checked inode.
 * The harness owns the initial scratch path; it must be a real private 0700 directory.
 * Source subdirectories remain public-readable. A failed in-place write aborts the gate.
 */
export function adaptStagedCandidateApiFixture(scratch, options) {
    const descriptors = [];
    const directoryFlags =
        constants.O_RDONLY | constants.O_DIRECTORY | constants.O_NOFOLLOW;
    // Track every opened handle; only absent optional descendants may skip the
    // adapter, while failures opening the required scratch remain visible.
    const openOptional = (path, flags, optional = true) => {
        try {
            const descriptor = openSync(path, flags);
            descriptors.push(descriptor);
            return descriptor;
        } catch (error) {
            if (optional && error.code === "ENOENT") return undefined;
            throw error;
        }
    };
    // Release all handles in reverse order even if one close fails; cleanup
    // failure prevents the caller from reporting a successful native gate.
    const closeAll = () => {
        let failure;
        for (const descriptor of descriptors.reverse())
            try {
                closeSync(descriptor);
            } catch (error) {
                failure ??= error;
            }
        if (failure) throw failure;
    };
    try {
        let parent;
        for (const [index, name] of [scratch, "scripts", "testing"].entries()) {
            const descriptor = openOptional(
                index === 0 ? name : `/proc/self/fd/${parent}/${name}`,
                directoryFlags,
                index !== 0,
            );
            if (descriptor === undefined) return false;
            const info = fstatSync(descriptor);
            assert(
                info.isDirectory() && info.uid === process.getuid(),
                "Candidate fixture directories must be real and owned.",
            );
            if (index === 0)
                assert.equal(
                    info.mode & 0o7777,
                    0o700,
                    "Candidate fixture scratch must remain private 0700.",
                );
            parent = descriptor;
        }
        const descriptor = openOptional(
            `/proc/self/fd/${parent}/api.mjs`,
            constants.O_RDWR | constants.O_NOFOLLOW | constants.O_NONBLOCK,
        );
        if (descriptor === undefined) return false;
        const info = fstatSync(descriptor);
        assert(
            info.isFile() && info.uid === process.getuid() && info.nlink === 1,
            "Candidate API fixture must be an owned regular file with one link.",
        );
        // Complete validation and adaptation before modifying the opened inode.
        const bytes = Buffer.from(
            adaptCandidateApiFixture(readFileSync(descriptor, "utf8"), options),
            "utf8",
        );
        let position = 0;
        while (position < bytes.length) {
            const remaining = bytes.length - position;
            const written = writeSync(
                descriptor,
                bytes,
                position,
                remaining,
                position,
            );
            assert(
                Number.isSafeInteger(written) && written > 0 && written <= remaining,
                "Candidate fixture write made no valid progress.",
            );
            position += written;
        }
        ftruncateSync(descriptor, bytes.length);
        fsyncSync(descriptor);
        return true;
    } finally {
        closeAll();
    }
}

// Hold all three loopback reservations together so the OS cannot return a port
// released by an earlier allocation. The factory seam lets the socket regression
// exercise a real bind failure; production always creates ordinary net servers.
// An injected factory must return fresh, unbound servers owned by this call.
// Return only after every temporary listener is closed, including partial failure.
// Docker owns the subsequent binds; these reservations cannot span that handoff.
export async function allocateCandidatePorts(createListener = createServer) {
    const listeners = [];
    try {
        const ports = {};
        for (const kind of ["public", "api", "mail"]) {
            const server = createListener();
            listeners.push(server);
            await new Promise((done, fail) =>
                server.once("error", fail).listen(0, "127.0.0.1", done),
            );
            ports[kind] = server.address().port;
        }
        return ports;
    } finally {
        await Promise.all(
            listeners.map(
                (server) =>
                    new Promise((done, fail) =>
                        server.close((error) => {
                            // A failed bind has no listening handle, but earlier leases still
                            // need closing. Other close errors must fail the native gate.
                            if (error && error.code !== "ERR_SERVER_NOT_RUNNING") fail(error);
                            else done();
                        }),
                    ),
            ),
        );
    }
}

/** Accept only a completed candidate-owned probe receipt, never an empty success exit. */
export function financialProbeReceipt(output, phase) {
    const result = JSON.parse(output.trim().split("\n").at(-1));
    assert.equal(result?.kind, "accepted-financial-witness");
    assert.equal(result.phase, phase);
    assert([1, 2].includes(result.claims));
    assert.equal(result.invoices, 1);
    assert.equal(typeof result.commissioned, "boolean");
    assert.equal(result.claims, result.commissioned ? 2 : 1);
    assert.equal(result.foreignDenied, true);
    assert.match(result.snapshotSha256, /^[a-f0-9]{64}$/);
    return result;
}

const originalCourseOriginMigration = "20261124062130_course_run_creation_origin.sql";
const repairedCourseOriginMigration = "20261124072614_protect_course_run_origin_for_service_writes.sql";
const fileValidationMigration = "20261201120000_file_format_validation_only.sql";
const deferredLegacyMigrations = new Set([
    "20261128123500_bound_job_discovery_authorization.sql",
    "20261128123600_include_discovery_status_projection.sql",
    "20261128123700_repair_discovery_scope_status.sql",
  "20261128123800_lecturer_expense_local_dates.sql",
  "20261128123900_dashboard_financial_summary.sql",
  "20261128124000_bound_encrypted_chat_history.sql",
    "20261128124100_notification_defaults_and_scoped_delivery.sql",
    "20261128124200_notification_channel_matrix.sql",
    "20261129024658_enforce_course_takeover_requirements.sql",
    "20261129030244_course_preparation_and_company_platform.sql",
    "20261129044000_course_meeting_response_platform_flag.sql",
    "20261129050000_owner_lecturer_prerequisites.sql",
    "20261130061000_repin_course_content_on_reactivation.sql",
]);

/** Resolve the baseline schema without mixing file-validation code and migrations from different revisions. */
export function acceptedBaselineMigrations(migrations) {
    // The scanner-free release has all preceding migrations applied. Filtering
    // them out would pair its file gateway with an older, scanner-era schema.
    if (migrations.includes(fileValidationMigration)) return migrations;
    // Explicitly archived scanner-era releases still model their historical
    // deployed schema and exercise the forward migration from there.
    return migrations.some((name) => deferredLegacyMigrations.has(name))
        ? migrations.filter((name) => !deferredLegacyMigrations.has(name))
        : migrations;
}

/** Provision fictional records before the exact historical trigger that blocked service-role inserts. */
export function baselineFixtureMigrations(migrations) {
    migrations = acceptedBaselineMigrations(migrations);
    if (!migrations.includes(originalCourseOriginMigration) ||
        migrations.includes(repairedCourseOriginMigration))
        return migrations;
    assert.equal(
        migrations.at(-1),
        originalCourseOriginMigration,
        "The historical course-origin provisioning exception requires the exact final baseline migration.",
    );
    return migrations.slice(0, -1);
}

// Start owned Compose resources, verify data before/after upgrading, and clean up only resources covered by the ownership contract.
export async function checkCandidate({
                                         baselineRoot,
                                         candidateRoot = root,
                                         baselineCommit,
                                         proofOutput,
                                     } = {}) {
    requireReplayMode();
    assert(
        typeof baselineRoot === "string" && isAbsolute(baselineRoot),
        "An explicit archived baseline checkout is required.",
    );
    baselineRoot = resolve(baselineRoot);
    candidateRoot = resolve(candidateRoot);
    if (proofOutput) {
        assert.match(baselineCommit ?? "", /^[a-f0-9]{40}$/);
        assert(isAbsolute(proofOutput));
        proofOutput = resolve(proofOutput);
        for (
            let parent = dirname(proofOutput);
            parent !== dirname(parent);
            parent = dirname(parent)
        )
            if (existsSync(parent))
                assert(
                    !lstatSync(parent).isSymbolicLink(),
                    "Proof output cannot traverse symlinked directories.",
                );
        for (const checkout of [root, candidateRoot, baselineRoot]) {
            const path = relative(checkout, proofOutput);
            assert(
                path === ".." || path.startsWith("../"),
                "Proof output must stay outside source checkouts.",
            );
        }
        assert(
            !existsSync(proofOutput),
            "Refusing to overwrite an existing proof.",
        );
    }
    for (const source of [baselineRoot, candidateRoot]) {
        assert(!lstatSync(source).isSymbolicLink());
        for (const file of [
            "package.json",
            "deploy/hostinger/compose.yml",
            "deploy/hostinger/selfhost/compose.yml",
        ])
            assert(lstatSync(join(source, file)).isFile());
    }
    assert(
        totalmem() >= 6 * 1024 ** 3,
        "Candidate checks require a separate runner with at least 6 GiB of RAM.",
    );
    const dockerHost = await assertLocalDocker();
    const project = "luminovia-portal-test-" + randomBytes(12).toString("hex");
    const scratch = mkdtempSync(join(tmpdir(), "luminovia-candidate-"));
    const scope = {project, network: project + "-backend", directory: scratch};
    const environment = cleanEnvironment({DOCKER_HOST: dockerHost});
    delete environment.DOCKER_CONTEXT;
    for (const key of Object.keys(environment))
        if (
            /^(POSTGRES_|JWT_|PG|ANON_KEY$|SERVICE_ROLE_KEY$|DATABASE_|GH_|GITHUB_TOKEN$|ACTIONS_ID_TOKEN|NPM_TOKEN$|SSH_AUTH_SOCK$|NODE_TLS_REJECT_UNAUTHORIZED$|NODE_EXTRA_CA_CERTS$)/.test(
                key,
            )
        )
            delete environment[key];
    let secrets = [],
        configuration,
        networkCreated = false,
        cleanupMode = false,
        cancelled = false,
        summary,
        postgresProof;
    let activeChild;
    const abort = () => {
        cancelled = true;
        if (activeChild?.pid) {
            try {
                process.kill(-activeChild.pid, "SIGTERM");
            } catch {
                /* already exited */
            }
        }
    };
    process.once("SIGINT", abort);
    process.once("SIGTERM", abort);
    const run = (file, args, options = {}) =>
        new Promise((done, fail) => {
            if (cancelled && !cleanupMode) {
                fail(new Error("Candidate check cancelled."));
                return;
            }
            const child = spawn(file, args, {
                cwd: options.cwd ?? scratch,
                env: options.env ?? environment,
                stdio: ["pipe", "pipe", "pipe"],
                detached: true,
            });
            if (!cleanupMode) activeChild = child;
            let output = "",
                errors = "";
            child.stdout.on("data", (data) => {
                output = (output + data).slice(-8 * 1024 ** 2);
            });
            child.stderr.on("data", (data) => {
                errors = (errors + data).slice(-8 * 1024 ** 2);
            });
            child.stdin.once("error", fail);
            const timeout = setTimeout(() => {
                try {
                    process.kill(-child.pid, "SIGTERM");
                } catch {
                    /* exited */
                }
            }, options.timeout ?? 120000);
            child.once("error", (error) => {
                clearTimeout(timeout);
                fail(error);
            });
            child.once("close", (code) => {
                clearTimeout(timeout);
                if (activeChild === child) activeChild = null;
                if (code === 0)
                    done(
                        (options.includeStderr ? errors + "\n" + output : output).trim(),
                    );
                else
                    fail(
                        new Error(candidateCommandFailure(file, errors, output, secrets)),
                    );
            });
            child.stdin.end(options.input);
        });
    const docker = (args, options) => run("docker", args, options);
    const composeFile = join(scratch, "candidate-compose.json");
    const compose = (args, options) =>
        docker(
            [
                "compose",
                "--project-name",
                project,
                "--project-directory",
                scratch,
                "-f",
                composeFile,
                ...args,
            ],
            options,
        );
    const inspect = async (name) =>
        JSON.parse(await docker(["inspect", name]))[0];
    const owned = async (name) => {
        const value = await inspect(name);
        assert.equal(
            value.Config.Labels[ownershipLabel],
            project,
            "Refusing an unrelated container.",
        );
        return value;
    };
    const sql = (source, timeout = 180000) =>
        docker(
            [
                "exec",
                "-i",
                "supabase_db_" + project,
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
            {input: source, timeout},
        );
    let failure, cleanupFailure;
    try {
        console.log("Candidate: preparing fictional isolated self-host topology.");
        const stageSource = (sourceRoot) =>
            stageCandidateSource(sourceRoot, scratch);
        const baselineInventory = stageSource(baselineRoot);
        symlinkSync(join(root, "node_modules"), join(scratch, "node_modules"));
        writeFileSync(join(scratch, "package.json"), '{"type":"module"}\n');
        writeFileSync(
            join(scratch, "supabase/config.toml"),
            `project_id = "${project}"\n`,
        );
        const ports = await allocateCandidatePorts();
        assert.equal(new Set(Object.values(ports)).size, 3);
        const origin = "https://127.0.0.1:" + ports.public;
        const envFile = join(scratch, "selfhost.env");
        const generated = createConfiguration(envFile, {
            portalOrigin: origin,
            apiOrigin: origin + "/backend",
            dataDirectory: join(scratch, "runtime-data"),
            network: scope.network,
        });
        generated.server.PORTAL_DOMAIN = "candidate.invalid";
        generated.server.PORTAL_WWW_DIR = join(scratch, "www");
        generated.server.PORTAL_MAIL_TEMPLATE_ORIGIN = "http://web:8080";
        // Candidate Auth messages stay in Mailpit without any external SMTP provider.
        generated.server.SMTP_HOST = "mailpit";
        generated.server.SMTP_PORT = "1025";
        generated.server.SMTP_USER = "";
        generated.server.SMTP_PASS = "";
        secrets = [
            ...Object.entries(generated.server)
                .filter(([key]) => /KEY|SECRET|PASS|TOKEN|USERNAME/.test(key))
                .map(([, value]) => value),
            ...Object.entries(generated.notification)
                .filter(([key]) => /KEY|SECRET|PASS|TOKEN|USERNAME/.test(key))
                .map(([, value]) => value),
        ];
        // Only the fresh private candidate file receives Mailpit overrides.
        const candidateText = Object.entries(generated.server).map(([key, value]) => {
            if (/[\r\n\0']/.test(value)) throw new Error("invalid candidate setting");
            return key + "='" + value + "'\n";
        }).join("");
        writeFileSync(envFile, candidateText, {flag: "w", mode: 0o600});
        mkdirSync(join(scratch, "certs"));
        await run("openssl", candidateCertificateArguments(join(scratch, "certs")));
        mkdirSync(join(scratch, "www/releases/candidate"), {recursive: true});
        writeFileSync(
            join(scratch, "www/releases/candidate/index.html"),
            "<!doctype html><title>Fictional candidate fixture</title>",
        );
        symlinkSync("releases/candidate", join(scratch, "www/current"));
        const renderConfiguration = async ({archivedBaseline = false} = {}) => {
            const templates = join(scratch, "deploy/hostinger/mail-templates");
            mkdirSync(templates, {recursive: true});
            for (const name of ["invite", "recovery"])
                copyFileSync(
                    join(scratch, "supabase/templates", name + ".html"),
                    join(templates, name + ".html"),
                );
            const caddy = readFileSync(
                join(scratch, "deploy/hostinger/Caddyfile"),
                "utf8",
            )
                .replace("admin off", "admin off\n auto_https off")
                .replace(
                    "{$PORTAL_DOMAIN} {",
                    "https://:8443 {\n tls /certs/cert.pem /certs/key.pem",
                );
            assert(!caddy.includes("{$PORTAL_DOMAIN} {"));
            writeFileSync(
                join(scratch, "deploy/hostinger/Caddyfile"),
                caddy +
                "\nhttps://:8444 {\n tls /certs/cert.pem /certs/key.pem\n reverse_proxy api:8000\n}\nhttps://:8445 {\n tls /certs/cert.pem /certs/key.pem\n reverse_proxy mailpit:8025\n}\nhttp://:8080 {\n handle_path /mail-templates/* {\n root * /mail-templates\n file_server\n }\n}\n",
            );
            const rendered = [];
            for (const subdirectory of [
                "deploy/hostinger/selfhost",
                "deploy/hostinger",
            ]) {
                const location = join(scratch, subdirectory);
                rendered.push(
                    JSON.parse(
                        await docker([
                            "compose",
                            "--project-directory",
                            location,
                            "--env-file",
                            envFile,
                            "-f",
                            join(location, "compose.yml"),
                            "config",
                            "--format",
                            "json",
                        ]),
                    ),
                );
            }
            configuration = {
                name: project,
                services: {...rendered[0].services, ...rendered[1].services},
                networks: {backend: {external: true, name: scope.network}},
                volumes: {},
            };
            // Refresh the scanner fixture only in the isolated archived topology.
            // Leave the source archive, candidate services and scan policy intact.
            if (archivedBaseline && configuration.services.clamav && process.arch === "x64") {
                configuration.services.clamav.image = legacyClamAvAmd64Image;
            }
            // Exercise GoTrue through the real relay for candidates with the
            // shared loopback setup. Baseline versions retain direct capture.
            const relay = configuration.services["mail-relay"];
            if (relay?.network_mode === "service:auth") {
                relay.environment.PORTAL_MAIL_RELAY_CAPTURE_PENDING = "true";
                Object.assign(configuration.services.auth.environment, {
                    GOTRUE_SMTP_HOST: "127.0.0.1",
                    GOTRUE_SMTP_PORT: "2525",
                    GOTRUE_SMTP_USER: generated.server.MAIL_RELAY_USERNAME,
                    GOTRUE_SMTP_PASS: generated.server.MAIL_RELAY_PASSWORD,
                });
            }
            for (const config of rendered)
                for (const [name] of Object.entries(config.volumes ?? {}))
                    configuration.volumes[name] = {
                        name: project + "_" + name,
                        labels: {[ownershipLabel]: project},
                    };
            for (const service of Object.values(configuration.services)) {
                service.labels = {...service.labels, [ownershipLabel]: project};
                service.restart = "no";
                service.ports = [];
            }
            configuration.services.db = {
                ...candidateDatabaseOptions(configuration.services.db),
                container_name: "supabase_db_" + project,
            };
            configuration.services.web.ports = Object.entries(ports).map(
                ([kind, published]) => ({
                    target: {public: 8443, api: 8444, mail: 8445}[kind],
                    published: String(published),
                    host_ip: "127.0.0.1",
                    protocol: "tcp",
                }),
            );
            configuration.services.web.volumes.push({
                type: "bind",
                source: join(scratch, "certs"),
                target: "/certs",
                read_only: true,
            });
            assertCandidateConfiguration(configuration, scope, {archivedBaseline});
            writeFileSync(composeFile, JSON.stringify(configuration), {
                mode: 0o600,
            });
            await compose(["config", "--quiet"]);
        };
        // The archived baseline may have ClamAV and use direct Mailpit capture
        // before the relay was introduced. The candidate must use all ten current services.
        await renderConfiguration({archivedBaseline: true});
        await docker([
            "network",
            "create",
            "--label",
            ownershipLabel + "=" + project,
            scope.network,
        ]);
        networkCreated = true;
        console.log(
            "Candidate: pulling exact source pins and starting health-gated services.",
        );
        await compose(["pull", "--quiet"], {timeout: 600000});
        for (const name of ["postgres", "storage", "mailpit"])
            mkdirSync(join(scratch, "runtime-data", name), {
                recursive: true,
                mode: 0o700,
            });
        const storageImage = configuration.services.storage.image;
        const identity = (
            await docker([
                "run",
                "--rm",
                "--network",
                "none",
                "--label",
                ownershipLabel + "=" + project,
                "--entrypoint",
                "/bin/sh",
                storageImage,
                "-c",
                "id -u; id -g",
            ])
        ).split(/\s+/);
        assert(
            identity.length === 2 && identity.every((value) => /^\d+$/.test(value)),
        );
        await docker([
            "run",
            "--rm",
            "--network",
            "none",
            "--user",
            "0",
            "--label",
            ownershipLabel + "=" + project,
            "--mount",
            "type=bind,src=" +
            join(scratch, "runtime-data/storage") +
            ",dst=/candidate-data",
            "--entrypoint",
            "/bin/sh",
            configuration.services.web.image,
            "-c",
            "chown " +
            identity.join(":") +
            " /candidate-data; chmod 0700 /candidate-data",
        ]);
        await compose(["up", "-d", "--remove-orphans", "--wait", "--wait-timeout", "600"], {
            timeout: 660000,
        });
        const authContainer = await owned(await compose(["ps", "-q", "auth"]));
        for (const name of Object.keys(configuration.services).sort()) {
            const id = await compose(["ps", "-q", name]),
                value = await owned(id);
            assert.equal(value.State.Status, "running");
            if (name !== "web") assert.equal(value.State.Health.Status, "healthy");
            if (configuration.services[name].network_mode === "service:auth") {
                // A loopback relay shares the owned Auth namespace and has no
                // separate network endpoints in Docker inspect.
                assert.equal(name, "mail-relay");
                assert.equal(value.HostConfig.NetworkMode, "container:" + authContainer.Id);
                assert.deepEqual(Object.keys(value.NetworkSettings.Networks ?? {}), []);
            } else {
                assert.deepEqual(Object.keys(value.NetworkSettings.Networks), [scope.network]);
            }
            for (const bindings of Object.values(value.HostConfig.PortBindings ?? {}))
                for (const binding of bindings ?? [])
                    assert.equal(binding.HostIp, "127.0.0.1");
        }
        assert.equal(
            await sql(
                "SELECT (to_regclass('auth.users') IS NOT NULL AND to_regclass('storage.buckets') IS NOT NULL AND EXISTS(SELECT 1 FROM pg_publication WHERE pubname='supabase_realtime'))::text;",
            ),
            "true",
        );
        await sql(
            "CREATE SCHEMA IF NOT EXISTS supabase_migrations; CREATE TABLE IF NOT EXISTS supabase_migrations.schema_migrations(version text PRIMARY KEY, statements text[], name text);",
        );
        const stagedMigrations = ({migrationInventory}) => {
            const expected = new Map(migrationInventory.map(({path, sha256}) =>
                [path.slice("supabase/migrations/".length), sha256]));
            assert.deepEqual(
                readdirSync(join(scratch, "supabase/migrations")).sort(),
                [...expected.keys()],
                "Staged migration names differ from the verified inventory.",
            );
            return expected;
        };
        let upgradeMigrationBatch;
        const replay = async (expected, migrations, {upgrade = false} = {}) => {
            assert(
                migrations.length >= 14,
                "Complete application history is required.",
            );
            const applied = JSON.parse(
                await sql(
                    "SELECT coalesce(json_agg(json_build_object('version',version,'name',name,'source',statements[1])),'[]'::json)::text FROM supabase_migrations.schema_migrations;",
                ),
            );
            const sources = new Map(
                migrations.map((name) => {
                    const source = readFileSync(join(scratch, "supabase/migrations", name), "utf8");
                    assert.equal(hash(source), expected.get(name), "Staged migration contents changed.");
                    return [name, source];
                }),
            );
            const checkRecord = ({version, name, source}) => {
                const filename = version + "_" + name + ".sql";
                assert(
                    /^\d{14}$/.test(version) && typeof name === "string" &&
                    sources.has(filename) && sources.get(filename) === source,
                    "An applied baseline migration was changed or removed.",
                );
            };
            for (const record of applied) checkRecord(record);
            const versions = new Set(applied.map((record) => record.version));
            const lastApplied = [...versions].sort().at(-1);
            const batchStartedAt = performance.now();
            let pendingCount = 0;
            for (const filename of migrations)
                if (!versions.has(filename.slice(0, 14))) {
                    assert(
                        !lastApplied || filename.slice(0, 14) > lastApplied,
                        "Out-of-order candidate migration.",
                    );
                    let transactionTimeoutMs = migrationTransactionTimeoutMs;
                    if (upgrade) {
                        // This bound uses only the owned candidate's fixed PGDATA bind mount.
                        const databaseBytes = await sql("SELECT pg_database_size(current_database());");
                        assert.match(databaseBytes, /^[1-9][0-9]{0,18}$/);
                        const filesystem = statfsSync(join(scratch, "runtime-data/postgres"), {bigint: true});
                        assert(
                            filesystem.bavail * filesystem.bsize >= BigInt(databaseBytes) + migrationReserveBytes,
                            "Insufficient candidate database migration headroom.",
                        );
                        transactionTimeoutMs = Math.min(
                            migrationTransactionTimeoutMs,
                            Math.floor(migrationBatchTimeoutMs - (performance.now() - batchStartedAt)),
                        );
                        assert(transactionTimeoutMs > 0, "Candidate migration batch deadline exceeded.");
                    }
                    await sql(
                        migrationWithHistory(filename, sources.get(filename), transactionTimeoutMs),
                        transactionTimeoutMs + 30_000,
                    );
                    pendingCount++;
                }
            if (upgrade) {
                upgradeMigrationBatch = {
                    pendingMigrations: pendingCount,
                    durationMs: Math.round(performance.now() - batchStartedAt),
                };
            }
            const recorded = JSON.parse(
                await sql(
                    "SELECT json_agg(json_build_object('version',version,'name',name,'source',statements[1]) ORDER BY version)::text FROM supabase_migrations.schema_migrations;",
                ),
            );
            assert.equal(recorded.length, migrations.length);
            for (const record of recorded) checkRecord(record);
        };
        const baselineSources = stagedMigrations(baselineInventory);
        const baselineMigrations = acceptedBaselineMigrations([...baselineSources.keys()]);
        const fixtureMigrations = baselineFixtureMigrations(baselineMigrations);
        await replay(baselineSources, fixtureMigrations);
        await sql("NOTIFY pgrst,'reload schema';");
        const fixtureEnvironment = {
            SUPABASE_URL: "https://127.0.0.1:" + ports.api,
            SUPABASE_SERVICE_ROLE_KEY: generated.server.SERVICE_ROLE_KEY,
            SUPABASE_ANON_KEY: generated.server.ANON_KEY,
            E2E_PASSWORD:
                "Candidate!" + randomBytes(24).toString("base64url") + "Aa9",
            PORTAL_APP_ORIGIN: origin,
            E2E_BASE_URL: origin,
            E2E_MAILPIT_URL: "https://127.0.0.1:" + ports.mail,
        };
        secrets.push(fixtureEnvironment.E2E_PASSWORD);
        writeFileSync(
            join(scratch, ".env.test.local"),
            Object.entries(fixtureEnvironment)
                .map(([key, value]) => key + "=" + value)
                .join("\n") + "\n",
            {mode: 0o600},
        );
        const childEnvironment = {
            ...environment,
            ...fixtureEnvironment,
            PORTAL_TEST_MODE: "1",
            PORTAL_CANDIDATE_OWNER: project,
            PORTAL_DB_CONTAINER: "supabase_db_" + project,
            NODE_EXTRA_CA_CERTS: join(scratch, "certs/cert.pem"),
            // The actual Python SMTP worker also calls the candidate HTTPS API.
            // Trust only this fixture CA, retaining hostname/certificate checks.
            SSL_CERT_FILE: join(scratch, "certs/cert.pem"),
        };
        console.log(
            "Candidate: baseline initialized; retaining password-only Auth/private event/file bytes and accepted claims/invoice snapshots.",
        );
        await run(process.execPath, [join(scratch, "scripts/local-seed.mjs")], {
            env: childEnvironment,
            timeout: 240000,
        });
        if (fixtureMigrations !== baselineMigrations) {
            console.log("Candidate: completing the exact baseline migration history after fictional provisioning.");
            await replay(baselineSources, baselineMigrations);
            await sql("NOTIFY pgrst,'reload schema';");
        }
        const probe = join(
            root,
            "deploy/hostinger/maintenance/candidate-upgrade-probe.mjs",
        );
        const financialBefore = financialProbeReceipt(
            await run(process.execPath, [probe, "--create"], {
                env: childEnvironment,
                timeout: 120000,
            }),
            "--create",
        );
        console.log(JSON.stringify(financialBefore));
        const baselineImages = Object.fromEntries(
            Object.entries(configuration.services).map(([name, service]) => [
                name,
                service.image,
            ]),
        );
        const roleSnapshotSQL =
            "SELECT json_build_object('roles',(SELECT json_agg(r ORDER BY r.rolname) FROM (SELECT rolname,rolsuper,rolinherit,rolcreaterole,rolcreatedb,rolcanlogin,rolreplication,rolconnlimit,rolbypassrls,rolvaliduntil FROM pg_roles) r),'memberships',(SELECT json_agg(m ORDER BY m.role,m.member,m.grantor) FROM (SELECT r.rolname AS role,u.rolname AS member,g.rolname AS grantor,a.admin_option,a.inherit_option,a.set_option FROM pg_auth_members a JOIN pg_roles r ON r.oid=a.roleid JOIN pg_roles u ON u.oid=a.member JOIN pg_roles g ON g.oid=a.grantor) m))::text;";
        const baselineRoles = JSON.parse(await sql(roleSnapshotSQL));
        // Stop writers before replacing mounted source; all data, keys and volumes survive.
        await compose(["stop"], {timeout: 120000});
        const candidateInventory = stageSource(candidateRoot);
        await renderConfiguration();
        assert.match(baselineImages.db, /^supabase\/postgres:17\./);
        assert.match(
            configuration.services.db.image,
            /^supabase\/postgres:17\./,
            "Major PostgreSQL upgrades require a dedicated migration procedure.",
        );
        const changedServices = changedRuntimeServices(
            baselineImages,
            Object.fromEntries(
                Object.entries(configuration.services).map(([name, service]) => [
                    name,
                    service.image,
                ]),
            ),
        );
        await compose(["pull", "--quiet"], {timeout: 600000});
        await compose(
            ["up", "-d", "--remove-orphans", "--wait", "--wait-timeout", "600", "--force-recreate"],
            {timeout: 660000},
        );
        assert.equal(
            await docker([
                "ps",
                "-aq",
                "--filter",
                "label=com.docker.compose.project=" + project,
                "--filter",
                "label=com.docker.compose.service=clamav",
            ]),
            "",
            "The retired scanner service remains in the candidate Compose project.",
        );
        for (const name of Object.keys(configuration.services).sort()) {
            const value = await owned(await compose(["ps", "-q", name]));
            assert.equal(value.State.Status, "running");
            if (name !== "web") assert.equal(value.State.Health.Status, "healthy");
        }
        const candidateSources = stagedMigrations(candidateInventory);
        const migrations = [...candidateSources.keys()];
        await replay(candidateSources, migrations, {upgrade: true});
        assert.deepEqual(
            JSON.parse(await sql(roleSnapshotSQL)),
            baselineRoles,
            "Baseline database roles, grantors and membership options changed.",
        );
        await sql("NOTIFY pgrst,'reload schema';");
        const financialAfter = financialProbeReceipt(
            await run(process.execPath, [probe, "--verify"], {
                env: childEnvironment,
                timeout: 120000,
            }),
            "--verify",
        );
        assert.deepEqual(
            {...financialAfter, phase: "--create"},
            financialBefore,
            "Pre/post-upgrade financial probe receipts differ",
        );
        console.log(JSON.stringify(financialAfter));
        console.log(
            "PASS candidate retained-data upgrade: " +
            changedServices.length +
            " changed runtime services; existing password-only Auth/roles/private event/file bytes, accepted financial/invoice snapshots and migration history survived.",
        );
        const publicGet = (path, headers = {}) =>
            new Promise((done, fail) => {
                const request = httpsRequest(
                    origin + path,
                    {
                        ca: readFileSync(join(scratch, "certs/cert.pem")),
                        headers,
                        timeout: 20000,
                    },
                    (response) => {
                        let body = "";
                        response.on("data", (chunk) => {
                            body += chunk;
                        });
                        response.on("end", () =>
                            done({
                                status: response.statusCode,
                                body,
                                headers: response.headers,
                            }),
                        );
                    },
                );
                request.once("error", fail);
                request.once("timeout", () =>
                    request.destroy(new Error("Candidate HTTPS timeout")),
                );
                request.end();
            });
        assert.equal((await publicGet("/")).status, 200);
        assert.equal((await publicGet("/backend/auth/v1/admin/users")).status, 404);
        const jwks = await publicGet("/backend/auth/v1/.well-known/jwks.json", {
            apikey: generated.server.SUPABASE_PUBLISHABLE_KEY,
        });
        assert.equal(jwks.status, 200);
        assert(
            JSON.parse(jwks.body).keys.every(
                (key) =>
                    ["EC", "RSA", "OKP"].includes(key.kty) &&
                    !["d", "k", "p", "q"].some((field) => field in key),
            ),
        );
        let schemaReady = false;
        for (let attempt = 0; attempt < 50; attempt++) {
            const response = await publicGet(
                "/backend/rest/v1/profiles?select=id&limit=1",
                {
                    apikey: generated.server.SERVICE_ROLE_KEY,
                    Authorization: "Bearer " + generated.server.SERVICE_ROLE_KEY,
                },
            );
            if (response.status === 200) {
                schemaReady = true;
                break;
            }
            await new Promise((done) => setTimeout(done, 200));
        }
        assert(schemaReady, "Candidate REST schema did not finish loading.");
        // The retained baseline can predate candidate-only commercial settings.
        // Bootstrap fictional acceptance data only after the upgrade/retention proof,
        // using the same exact owned project and environment as the API suites.
        await run(process.execPath, [join(scratch, "scripts/local-seed.mjs")], {
            env: childEnvironment,
            timeout: 240000,
        });
        // Migration history does not guarantee that a restored baseline retained
        // the canonical public curriculum rows. Restore them idempotently in this
        // owned disposable candidate only, after retained customer data was proven.
        const catalogueSql = (
            await run(
                process.execPath,
                [join(scratch, "scripts/course-catalogue.mjs"), "--sql"],
                {env: childEnvironment, timeout: 30000},
            )
        ).trim();
        assert.match(
            catalogueSql,
            /^-- BEGIN GENERATED COURSE CATALOGUE[\s\S]*-- END GENERATED COURSE CATALOGUE$/,
            "Only the reviewed canonical catalogue SQL may be restored.",
        );
        await run(
            "docker",
            [
                "exec", "-i", "supabase_db_" + project,
                "psql", "-U", "postgres", "-d", "postgres", "-X", "-q",
                "-v", "ON_ERROR_STOP=1",
            ],
            {env: childEnvironment, input: catalogueSql, timeout: 30000},
        );
        console.log(
            "Candidate: TLS/public boundaries, retained-data proof and canonical curriculum fixture passed; running actual API suites.",
        );
        adaptStagedCandidateApiFixture(scratch, {
            project,
            apiPort: ports.api,
            recoveryPorts: {mail: ports.mail, public: ports.public},
        });
        const suites = candidateApiSuites(scratch);
        // The candidate shares one Supabase Auth service; concurrent fixture
        // deletion can fail inside GoTrue despite unique account IDs.
        for (const suite of suites) {
            await owned("supabase_db_" + project);
            await run(process.execPath, [join(scratch, "scripts", suite)], {
                env: childEnvironment,
                timeout: 240000,
            });
            console.log("PASS candidate " + suite);
        }
        summary = {
            status: "passed",
            topology: "actual candidate ten-service selfhost Compose",
            migrations: migrations.length,
            baselineUpgradePassed: true,
            upgradeMigrationBatch,
            changedServices,
            retainedPasswordOnlyAuthPrivateEventAndFile: true,
            retainedAcceptedClaimsAndInvoices: true,
            suites: suites.length,
            realTlsWebSockets: true,
            claims: 50,
            privateMailpit: true,
            fictionalOnly: true,
        };
        if (proofOutput && baselineImages.db !== configuration.services.db.image) {
            // Bind the final proof to the bytes replayed, even after the API probes.
            assert.deepEqual(maintenanceInventory(scratch), candidateInventory,
                "The candidate migration inventory changed after replay.");
            postgresProof = {
                schemaVersion: 1,
                sourceImage: baselineImages.db,
                targetImage: configuration.services.db.image,
                postgresMajor: 17,
                sourceCommit: baselineCommit,
                migrationInventory: candidateInventory.migrationInventory,
                migrationInventorySha256: candidateInventory.migrationInventorySha256,
                validation: {
                    kind: "isolated-selfhost-upgrade-fixture",
                    passed: true,
                    migrationSourcesExact: true,
                    existingCredentialsAndFileExact: true,
                    roleAndMembershipExact: true,
                    acceptedFinancialSnapshotsExact: true,
                },
                requiresLiveDataPreflight: true,
            };
        }
    } catch (error) {
        failure = error;
        // Preserve bounded, redacted service errors before owned cleanup destroys
        // the only evidence for failures in the isolated old or new runtime.
        for (const service of ["auth", "db", "functions", "clamav"]) {
            try {
                const id = await compose(["ps", "--all", "-q", service]);
                if (!id) continue;
                const inspection = await owned(id);
                if (service === "db") {
                    let cgroupEvents = "";
                    if (inspection.HostConfig?.CgroupnsMode === "private") {
                        try {
                            cgroupEvents = await docker(
                                ["exec", id, "cat", "/sys/fs/cgroup/memory.events"],
                                {timeout: 3000},
                            );
                        } catch {
                            // A stopped database or an older cgroup has only Docker's flag.
                        }
                    }
                    const memory = candidateDatabaseMemoryDiagnostics(inspection, cgroupEvents);
                    console.error(`Candidate db memory diagnostic: ${JSON.stringify(memory)}`);
                }
                const logs = await docker(["logs", "--tail", "2000", id], {
                    includeStderr: true,
                    timeout: 10000,
                });
                const errors = candidateServiceDiagnostics(service, logs, secrets);
                console.error(
                    `Candidate ${service} diagnostic: ${JSON.stringify(errors)}`,
                );
            } catch {
                console.error(`Candidate ${service} diagnostic unavailable.`);
            }
        }
        // Keep only structured Docker health signals for services whose health
        // probes or restart behavior can explain failures before migration.
        for (const service of ["mail-relay", "realtime", "storage"]) {
            try {
                const id = await compose(["ps", "--all", "-q", service]);
                if (!id) continue;
                const inspection = await owned(id);
                const health = candidateContainerHealthDiagnostics(service, inspection);
                console.error(
                    `Candidate ${service} health diagnostic: ${JSON.stringify(health)}`,
                );
            } catch {
                console.error(`Candidate ${service} health diagnostic unavailable.`);
            }
        }
    } finally {
        cleanupMode = true;
        try {
            const ids = (
                await docker([
                    "ps",
                    "-aq",
                    "--filter",
                    "label=" + ownershipLabel + "=" + project,
                ])
            )
                .split(/\s+/)
                .filter(Boolean);
            for (const id of ids) {
                await owned(id);
                await docker(["rm", "--force", id]);
            }
            const volumes = (
                await docker([
                    "volume",
                    "ls",
                    "-q",
                    "--filter",
                    "label=" + ownershipLabel + "=" + project,
                ])
            )
                .split(/\s+/)
                .filter(Boolean);
            for (const volume of volumes) {
                const metadata = JSON.parse(
                    await docker(["volume", "inspect", volume]),
                )[0];
                assert.equal(metadata.Labels[ownershipLabel], project);
                assert(volume.startsWith(project + "_"));
                await docker(["volume", "rm", volume]);
            }
            if (networkCreated) {
                const metadata = JSON.parse(
                    await docker(["network", "inspect", scope.network]),
                )[0];
                assert.equal(metadata.Labels[ownershipLabel], project);
                assert.equal(Object.keys(metadata.Containers).length, 0);
                await docker(["network", "rm", scope.network]);
            }
            if (configuration && existsSync(join(scratch, "runtime-data")))
                await docker([
                    "run",
                    "--rm",
                    "--network",
                    "none",
                    "--user",
                    "0",
                    "--label",
                    ownershipLabel + "=" + project,
                    "--mount",
                    "type=bind,src=" + scratch + ",dst=/candidate",
                    "--entrypoint",
                    "/bin/sh",
                    configuration.services.web.image,
                    "-c",
                    "rm -rf /candidate/runtime-data",
                ]);
            rmSync(scratch, {recursive: true, force: true});
            console.log(
                "Candidate owned containers, volumes, network and fictional scratch data cleaned.",
            );
        } catch (error) {
            cleanupFailure = error;
        }
        process.removeListener("SIGINT", abort);
        process.removeListener("SIGTERM", abort);
    }
    if (failure || cleanupFailure)
        throw new AggregateError(
            [failure, cleanupFailure].filter(Boolean),
            "Candidate acceptance or owned cleanup failed.",
        );
    if (postgresProof) {
        mkdirSync(resolve(proofOutput, ".."), {recursive: true, mode: 0o700});
        writeFileSync(proofOutput, JSON.stringify(postgresProof, null, 2) + "\n", {
            mode: 0o600,
            flag: "wx",
        });
    }
    console.log(JSON.stringify({...summary, cleanupPassed: true}));
}

if (
    process.argv[1] &&
    resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
    const args = process.argv.slice(2);
    if (args[0] === "--run") {
        try {
            assert(args.length >= 3 && args.length % 2 === 1);
            const options = {};
            for (let index = 1; index < args.length; index += 2) {
                assert(
                    ["--baseline-root", "--baseline-commit", "--proof-output"].includes(
                        args[index],
                    ) && !(args[index] in options),
                );
                options[args[index]] = args[index + 1];
            }
            await checkCandidate({
                baselineRoot: options["--baseline-root"],
                baselineCommit: options["--baseline-commit"],
                proofOutput: options["--proof-output"],
            });
        } catch (error) {
            console.error(error.message);
            for (const cause of error.errors ?? []) console.error(cause.message);
            process.exitCode = 1;
        }
    } else if (!args.length || (args.length === 1 && args[0] === "--help")) {
        console.log(
            "Read-only by default. --run --baseline-root ABSOLUTE_ARCHIVED_CHECKOUT tests a real retained-data old-to-candidate ten-service upgrade with fictional data and removes only owned resources. Requires Docker, OpenSSL and npm ci; never run on KVM1.",
        );
    } else {
        console.error(
            "Use --run --baseline-root ABSOLUTE_ARCHIVED_CHECKOUT, or --help.",
        );
        process.exitCode = 1;
    }
}
