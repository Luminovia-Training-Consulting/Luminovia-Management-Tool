/**
 * Canonical complete acceptance, or an explicitly selected CI phase, in an owned snapshot.
 * Every selected stage must pass; phase and cleanup failures remain visible in the private report.
 */
import {cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync,} from "node:fs";
import {basename, join} from "node:path";
import {availableParallelism} from "node:os";
import {createHash, randomBytes} from "node:crypto";
import {browserAcceptance, browserFailure, browserPlan, browserProjectSelection,} from "./testing/browser-evidence.mjs";
import {assertLocalQaMemory, localQaTempRoot} from "./runtime-qa-memory.mjs";
import {runtimeSnapshotSource} from "./runtime-snapshot.mjs";
import {runtimeTestArguments, runtimeTestPhasePlan,} from "./runtime-test-phase.mjs";
import {acquireTestLock, allocateTestServicePorts, assertTestPortsAvailable,} from "./runtime-test-lock.mjs";
import {runBounded} from "./testing/run-bounded.mjs";
import {prepareH5pBrowserRuntime} from "./testing/h5p-browser-runtime.mjs";
import {assertLocalDocker, cleanEnvironment, command, privateDirectory, privateWrite, root, runtimeDir,} from "./runtime-lib.mjs";

// Parse before acquiring a lock, copying source or reaching a Docker engine.
// Without explicit CLI arguments the canonical command always runs everything.
const phase = runtimeTestPhasePlan(runtimeTestArguments(process.argv, root));
const randomServicePorts = process.env.PORTAL_TEST_RANDOM_SERVICE_PORTS === "1";
const browserProjects = browserProjectSelection(
    process.env.PORTAL_BROWSER_PROJECT,
    phase.phase,
);
assertLocalQaMemory(3);
const run = randomBytes(4).toString("hex");
const project = `luminovia-portal-test-${run}`;
const artifacts = join(runtimeDir, "tests", run);
const releaseSharedLock = acquireTestLock({checkout: root});
let runDirectory;
try {
    // Fail before creating a snapshot or starting even proxy fixtures. The
    // shared lock serialises updated checkouts; the port probe catches old ones.
    await assertTestPortsAvailable(randomServicePorts ? [5273, 4273] : undefined);
    privateDirectory();
    runDirectory = mkdtempSync(join(localQaTempRoot(), "luminovia-portal-test-"));
    privateDirectory(join(runDirectory, "tmp"));
    privateDirectory(artifacts);
} catch (error) {
    if (runDirectory) rmSync(runDirectory, {recursive: true, force: true});
    releaseSharedLock();
    throw error;
}
const scratch = join(runDirectory, "source");
const env = cleanEnvironment({
    PORTAL_TEST_MODE: "1",
    // Share compiled modules only between children of this disposable run.
    NODE_COMPILE_CACHE: join(runDirectory, "node-compile-cache"),
    ...(randomServicePorts && {PORTAL_TEST_RANDOM_SERVICE_PORTS: "1"}),
    // Private registries and stand-alone fixtures need to stay outside the source snapshot.
    TMPDIR: join(runDirectory, "tmp"),
    PORTAL_DB_CONTAINER: `supabase_db_${project}`,
    E2E_BASE_URL: "http://127.0.0.1:5273",
    E2E_MAILPIT_URL: "http://127.0.0.1:55324",
    PORTAL_APP_ORIGIN: "http://127.0.0.1:5273",
});
let failure;
let localDockerReady = false;
let h5p;
const cancellation = new AbortController();
const evidence = {
    version: 1,
    supabaseImageProfile: env.SUPABASE_USE_SLIM_IMAGES === "1" ? "slim" : "standard",
    // A passed selected phase is not a claim that the other phase ran.
    phase: phase.phase,
    // PR CI may delegate only gates that run independently and are required by
    // the final preview gate; the canonical local command never sets these.
    externalGates: phase.externalGates,
    stagePlan: phase.stages,
    project,
    startedAt: new Date().toISOString(),
    status: "running",
    stages: [],
    browsers: {},
};
/** Persist only source/stage/workflow facts; raw process and browser data stay private. */
const saveEvidence = () =>
    privateWrite(
        join(artifacts, "acceptance.json"),
        JSON.stringify(evidence, null, 2) + "\n",
    );

/** Cancels the current stage; the outer finally path remains responsible for cleanup. */
const cancel = () => {
    console.log("Cancelling test; cleaning up isolated services …");
    cancellation.abort();
};
process.once("SIGINT", cancel);
process.once("SIGTERM", cancel);
try {
    saveEvidence();
    env.DOCKER_HOST = await assertLocalDocker();
    delete env.DOCKER_CONTEXT;
    localDockerReady = true;
    console.log(
        `Isolated test environment ${project}. Phase: ${phase.phase}. Supabase CLI image profile: ${evidence.supabaseImageProfile}. Development data remains unchanged.`,
    );
    cpSync(root, scratch, {
        recursive: true,
        filter: (source) => runtimeSnapshotSource(source, root),
    });
    // Fingerprint the actual sanitized source, including uncommitted/untracked
    // work. A Git HEAD alone would misidentify the bytes that are being tested.
    const sourceHash = createHash("sha256");

    /** Hash the copied, credential-filtered bytes before generated configuration changes. */
    function hashSource(directory, prefix = "") {
        for (const entry of readdirSync(directory, {withFileTypes: true}).sort(
            (a, b) => a.name.localeCompare(b.name),
        )) {
            const path = join(directory, entry.name);
            const name = `${prefix}${entry.name}`;
            if (entry.isDirectory()) hashSource(path, `${name}/`);
            else {
                const bytes = readFileSync(path);
                sourceHash.update(JSON.stringify([name, bytes.length]) + "\n");
                sourceHash.update(bytes);
            }
        }
    }

    hashSource(scratch);
    evidence.sourceSha256 = sourceHash.digest("hex");
    saveEvidence();
    // Independent cache directories; only immutable package contents are shared.
    mkdirSync(join(scratch, "node_modules"));
    for (const entry of readdirSync(join(root, "node_modules"), {
        withFileTypes: true,
    })) {
        if (entry.name.startsWith(".vite") || entry.name.startsWith(".cache"))
            continue;
        symlinkSync(
            join(root, "node_modules", entry.name),
            join(scratch, "node_modules", entry.name),
            entry.isDirectory() ? "dir" : "file",
        );
    }
    // Only the disposable copy receives the test project/ports; normal development source stays unchanged.
    const configPath = join(scratch, "supabase/config.toml");
    let config = readFileSync(configPath, "utf8");
    config = config
        .replaceAll("543", "553")
        .replaceAll(":5173", ":5273")
        .replace(/^project_id\s*=\s*"[^"]+"/m, `project_id = "${project}"`);
    if (randomServicePorts) config = await allocateTestServicePorts(config);
    writeFileSync(configPath, config);
    /** Run one required child command; cancellation/failure cannot be recorded as success. */
    const step = async (label, file, args, extra = {}, timeoutMs = 1200000) => {
        console.log(`\n[TEST] ${label}`);
        const item = {
            label,
            command: [basename(file), ...args],
            status: "running",
            startedAt: new Date().toISOString(),
        };
        evidence.stages.push(item);
        saveEvidence();
        try {
            const output = await command(file, args, {
                cwd: scratch,
                env: {...env, ...extra},
                timeoutMs,
                signal: cancellation.signal,
            });
            item.status = "passed";
            return output;
        } catch (error) {
            item.status = "failed";
            throw error;
        } finally {
            item.completedAt = new Date().toISOString();
            saveEvidence();
        }
    };
    /** Inventory all expected files/projects, execute them and retain truthful separate stage evidence. */
    const browserStage = async (
        stage,
        label,
        args,
        extra = {},
        timeoutMs = 1200000,
        projects = browserProjects,
    ) => {
        const directory = join(scratch, ".local/browser", stage);
        privateDirectory(directory);
        const stageEnv = {...extra, PORTAL_BROWSER_STAGE: stage};
        const projectArgs =
            projects.length === 1 ? ["--project", projects[0]] : [];
        const expectedFiles = readdirSync(join(scratch, "tests/e2e"), {
            recursive: true,
        })
            .filter(
                (file) =>
                    file.endsWith(".spec.ts") &&
                    (stage !== "application") === (file === "pwa.spec.ts"),
            )
            .sort();
        const planPath = join(directory, "plan.json");
        await step(
            `${label}: complete test selection`,
            "npx",
            [
                "--no-install",
                "playwright",
                "test",
                ...args,
                ...projectArgs,
                "--list",
                "--reporter=json",
            ],
            {...stageEnv, PLAYWRIGHT_JSON_OUTPUT_NAME: planPath},
        );
        const planned = browserPlan(JSON.parse(readFileSync(planPath, "utf8")), {
            files: expectedFiles,
            projects,
        });
        evidence.browsers[stage] = {
            status: "planned",
            planned: planned.length,
            files: expectedFiles,
        };
        saveEvidence();
        try {
            await step(
                label,
                "npx",
                ["--no-install", "playwright", "test", ...args, ...projectArgs],
                stageEnv,
                timeoutMs,
            );
            evidence.browsers[stage] = browserAcceptance(
                JSON.parse(readFileSync(join(directory, "report.json"), "utf8")),
                planned,
            );
        } catch (error) {
            try {
                evidence.browsers[stage] = {
                    ...browserFailure(
                        JSON.parse(readFileSync(join(directory, "report.json"), "utf8")),
                    ),
                    planned: planned.length,
                };
            } catch {
                // Missing/malformed execution evidence cannot replace the actual
                // command/acceptance failure or manufacture completed workflows.
                evidence.browsers[stage].status = "failed";
            }
            throw error;
        } finally {
            saveEvidence();
        }
    };
    const rustCheck = (label, action, example, args = []) =>
        step(label, "cargo", [
            action, "--locked", "--manifest-path", "backend/Cargo.toml",
            "--features", "finance-db", "--example", example, ...args,
        ]);
    if (phase.system) {
        if (!phase.externalGates.includes("quality")) {
            await step("Lint", "npm", ["run", "lint"]);
            await step("TypeScript", "npm", ["run", "typecheck"]);
            await step("Formatting", "npm", ["run", "format:check"]);
            await step("GitHub configuration formatting", "npx", [
                "--no-install", "prettier", "--check", ".github",
            ]);
            await step("Code quality", process.execPath, [
                "scripts/code-integrity.mjs", "--exports",
            ]);
        }
        const runtimeTests = readdirSync(join(scratch, "scripts"))
            .filter(
                (name) => name.startsWith("runtime-") && name.endsWith(".test.mjs"),
            )
            .map((name) => `scripts/${name}`);
        if (runtimeTests.length)
            await step("Runtime security checks", process.execPath, [
                "--test",
                // The exact source proof already ran via the CLI or its required
                // external quality gate. Keep all synthetic analyser regressions.
                "--test-skip-pattern=^delivered frontend source passes the static connection audit$",
                ...runtimeTests,
            ]);
        if (!phase.externalGates.includes("coverage"))
            await step("Unit and component tests and coverage", "npm", [
                "run",
                "test:coverage",
            ]);
        await step("Production dependencies", "npm", [
            "audit",
            "--omit=dev",
            "--audit-level=low",
        ]);
        const functions = join(scratch, "supabase/functions");
        const handlerTests = [];
        const entries = [];

        /** Discovers delivered Edge entry points and tests recursively so new functions do not silently escape verification. */
        function find(path) {
            for (const entry of readdirSync(path, {withFileTypes: true})) {
                const child = join(path, entry.name);
                if (entry.isDirectory()) find(child);
                else if (entry.name.endsWith("_test.ts")) handlerTests.push(child);
                else if (entry.name === "index.ts") entries.push(child);
            }
        }

        if (existsSync(functions)) find(functions);
        // Pinned npm: imports and control-character rejection are intentional here.
        // Promise-shaped test doubles may be async without awaiting real I/O; keep
        // require-await active on production Edge source and relax it only in tests.
        if (entries.length)
            await step("Edge source lint", process.execPath, [
                join(scratch, "node_modules/deno/bin.cjs"),
                "lint",
                "--rules-exclude=no-import-prefix,no-control-regex",
                "--ignore=**/*_test.ts",
                functions,
            ]);
        if (handlerTests.length) {
            await step("Edge-Test-Lint", process.execPath, [
                join(scratch, "node_modules/deno/bin.cjs"),
                "lint",
                "--rules-exclude=no-import-prefix,no-control-regex,require-await",
                ...handlerTests,
            ]);
            await step("Edge-Unit-Tests", process.execPath, [
                join(scratch, "node_modules/deno/bin.cjs"),
                "test",
                "--allow-env",
                `--allow-read=${join(functions, "course-documents/assets")}`,
                ...handlerTests,
            ]);
        }
        // One Deno invocation checks the entire set and reuses the shared
        // dependency graph across entry points.
        if (entries.length)
            await step("Edge type checks", process.execPath, [
                join(scratch, "node_modules/deno/bin.cjs"),
                "check",
                ...entries.sort(),
            ]);
        // Keep release/update safety in the same local command as application QA.
        await step("SMTP-Benachrichtigungsschutz", "python3", [
            "-W",
            "error::ResourceWarning",
            "-m",
            "unittest",
            "discover",
            "-s",
            "scripts",
            "-p",
            "test_notification_mail_worker.py",
        ]);
        await step("Private SMTP relay boundaries", "python3", [
            "-W",
            "error::ResourceWarning",
            "-m",
            "unittest",
            "discover",
            "-s",
            "scripts",
            "-p",
            "test_mail_relay.py",
        ]);
        // These checks use fixtures and owned proxy containers, never the hosted VM.
        const hosting = join(scratch, "deploy/hostinger");
        const academyRecovery = existsSync(join(scratch, "deploy/academy/test_recovery.py"));
        if (academyRecovery || existsSync(join(hosting, "backups"))) {
            // The crypto fixtures otherwise skip successfully when their tools are
            // absent. Require real age binaries before claiming complete local QA.
            for (const [label, binary] of [
                ["age encryption tool", env.AGE_TEST_BINARY || "age"],
                ["age key generation tool", env.AGE_KEYGEN_TEST_BINARY || "age-keygen"],
            ]) {
                const version = await step(label, binary, ["--version"]);
                if (!/^v?1\.\d+\.\d+$/.test(version.trim()))
                    throw new Error(
                        "The encrypted-backup fixtures require a stable age 1.x tool version; verification stopped before crypto tests.",
                    );
            }
        }
        if (academyRecovery)
            await step("Academy encrypted transfer and recovery", "python3", [
                "-m", "unittest", "discover", "-s", "deploy/academy", "-p", "test_*.py",
            ]);
        if (existsSync(hosting)) {
            if (existsSync(join(hosting, "test_reset_live.py"))) {
                await step("Operator reset guards and recovery", "python3", [
                    join(hosting, "test_reset_live.py"),
                ]);
            }
            for (const area of ["updates", "maintenance", "backups"])
                if (existsSync(join(hosting, area)))
                    await step(`Update and recovery safeguards ${area}`, "python3", [
                        "-m",
                        "unittest",
                        "discover",
                        "-s",
                        `deploy/hostinger/${area}`,
                        "-p",
                        "test_*.py",
                    ]);
            const coursePdfTest = "course-documents.test.mjs";
            const releaseTests = [
                ...readdirSync(hosting)
                    .filter((name) => /^reviewed-.*\.test\.mjs$/.test(name))
                    .map((name) => `deploy/hostinger/${name}`),
                ...readdirSync(join(hosting, "updates"))
                    .filter((name) => name.endsWith(".test.mjs"))
                    .map((name) => `deploy/hostinger/updates/${name}`),
                ...readdirSync(join(hosting, "selfhost"))
                    .filter((name) => name.endsWith(".test.mjs") && name !== coursePdfTest)
                    .map((name) => `deploy/hostinger/selfhost/${name}`),
                ...(existsSync(join(hosting, "backups"))
                    ? readdirSync(join(hosting, "backups"))
                        .filter((name) => name.endsWith(".test.mjs"))
                        .map((name) => `deploy/hostinger/backups/${name}`)
                    : []),
                ...(existsSync(join(hosting, "maintenance"))
                    ? readdirSync(join(hosting, "maintenance"))
                        .filter((name) => name.endsWith(".test.mjs"))
                        .map((name) => `deploy/hostinger/maintenance/${name}`)
                    : []),
            ].sort();
            await step(
                "Release packages and reviewed migration plans",
                process.execPath,
                ["--test", ...releaseTests],
            );
            await rustCheck("Private self-hosted gateway routes", "run", "selfhost_check", ["--", "--gateway-routing"]);
            // Exercise the shipped font in the pinned, read-only Edge Runtime.
            await step("Self-hosted Edge Runtime course PDF", process.execPath, [
                "--test", `deploy/hostinger/selfhost/${coursePdfTest}`,
            ]);
            await step("Caddy access and private boundaries", process.execPath, [
                "scripts/hostinger-caddy-check.mjs",
            ]);
            if (existsSync(join(hosting, "backups/test_complete_restore.mjs")))
                await step("Complete encrypted PostgreSQL and file recovery", process.execPath, [
                    "deploy/hostinger/backups/test_complete_restore.mjs",
                ]);
        }
    }
    if (phase.browser) {
        h5p = await prepareH5pBrowserRuntime(join(runDirectory, "h5p"));
        // Vite reloads this private snapshot configuration after the real
        // persistence check restarts the portal. The built PWA stays separate.
        privateWrite(join(scratch, ".env.development.local"), `VITE_H5P_CONTENT_HOST=${h5p.host}\n`);
    }
    await step("Start complete isolated services", process.execPath, [
        "scripts/runtime-cli.mjs",
        "start",
    ]);
    const localEnv = Object.fromEntries(
        readFileSync(join(scratch, ".env.test.local"), "utf8")
            .split("\n")
            .filter((line) => line.includes("="))
            .map((line) => {
                const index = line.indexOf("=");
                return [line.slice(0, index), line.slice(index + 1)];
            }),
    );
    Object.assign(env, localEnv, {
        E2E_BASE_URL: "http://127.0.0.1:5273",
        E2E_MAILPIT_URL: localEnv.E2E_MAILPIT_URL ?? "http://127.0.0.1:55324",
        PORTAL_APP_ORIGIN: "http://127.0.0.1:5273",
        PORTAL_DB_CONTAINER: `supabase_db_${project}`,
    });
    await step(
        "Real stop/start persistence including password Auth, profiles and Storage",
        process.execPath,
        ["scripts/runtime-persistence-check.mjs"],
    );
    // Nested startup/persistence commands deliberately discard PORTAL_* controls.
    // Seed the fictional commercial policy only here, after the real retention
    // proof, with this runner's exact owned QA identity. Normal development
    // startup and its insert-only seed keep choosing no commercial policy.
    await step(
        "Fictional commercial test configuration",
        process.execPath,
        ["scripts/local-seed.mjs"],
        {
            PORTAL_TEST_MODE: "1",
            PORTAL_DB_CONTAINER: `supabase_db_${project}`,
        },
    );
    if (phase.system) {
        // Snapshot migrations once so current-schema fixtures can clone the owned
        // template and historical fixtures can keep their explicit replays.
        env.PORTAL_TEST_DB_TEMPLATE = `portal_test_template_${run}`;
        await step(
            "Create one isolated migration snapshot for PostgreSQL fixtures",
            process.execPath,
            ["scripts/testing/prepare-database-template.mjs"],
        );
        await step(
            "PostgreSQL, RLS and 50 concurrent claims",
            "npm",
            ["run", "test:db", "--", "--core"],
            {PORTAL_TEST_DB_TEMPLATE: env.PORTAL_TEST_DB_TEMPLATE},
            40 * 60 * 1000,
        );
        const databaseSuites = readdirSync(join(scratch, "scripts"))
            .filter((name) => name.endsWith("-db-tests.mjs"))
            .sort();
        // Each suite creates and drops its own randomly named PostgreSQL database;
        // bounded parallelism reduces repeated migration replay without sharing fixtures.
        const maxSuiteWorkers = process.env.CI === "true" ? 4 : 2;
        const suiteWorkers = Math.max(1, Math.min(maxSuiteWorkers, availableParallelism()));
        await runBounded(databaseSuites, suiteWorkers, (script) =>
            step(`Additional SQL security cases ${script}`, process.execPath, [
                `scripts/${script}`,
            ]),
        );
        const apiSuites = readdirSync(join(scratch, "scripts"))
            .filter((name) => name.endsWith("-api-check.mjs"))
            .sort();
        // These suites share one Supabase Auth service. Concurrent account
        // deletion can fail inside GoTrue even with unique fixtures, so keep API
        // lifecycle checks sequential while SQL suites use isolated DB clones.
        for (const script of apiSuites)
            await step(`Real API ${script}`, process.execPath, [`scripts/${script}`]);
        await rustCheck("Local QA load safeguards", "test", "qa_load");
        if (process.env.LUMINOVIA_QA_LOAD_SESSIONS !== undefined)
            await rustCheck("Owned QA load measurement", "run", "qa_load");
        else
            console.log("QA load exercise disabled. Set LUMINOVIA_QA_LOAD_SESSIONS to 15 or 25 to measure the owned stack.");
        await step("Real Edge invitation and Mailpit", process.execPath, [
            "scripts/local-invite-check.mjs",
        ]);
    }
    if (phase.browser) {
        assertLocalQaMemory(2);
        // CI uses the Playwright-supported runner. A local desktop may already
        // support Chromium while lacking WebKit's system libraries.
        const includeWebKit = browserProjects.includes("desktop-chromium") &&
            (process.env.CI === "true" || process.env.PORTAL_BROWSER_WEBKIT === "true");
        const installSystemLibraries = process.env.CI === "true" &&
            process.env.PORTAL_BROWSER_SYSTEM_DEPS_READY !== "1";
        await step("Install test browsers", "npx", [
            "--no-install",
            "playwright",
            "install",
            ...(installSystemLibraries ? ["--with-deps"] : []),
            "chromium",
            ...(includeWebKit ? ["webkit"] : []),
        ]);
        const player = "deploy/lms-content/h5p";
        await step("Install pinned H5P player dependencies", "npm", [
            "--prefix", player, "ci", "--ignore-scripts",
        ]);
        await step("Build isolated H5P player and verified browser sample", process.execPath, [
            `${player}/build.mjs`,
        ], {LUMINOVIA_H5P_BUILD_TEST_SAMPLE: h5p.sample});
        await h5p.start(join(scratch, player, "dist"), env.E2E_BASE_URL, cancellation.signal);
        // Projects run sequentially against one Auth service. Give each one
        // the same aggregate budget CI uses for a single browser project.
        await browserStage(
            "application",
            "Desktop and mobile browsers",
            ["--grep-invert", "built PWA"],
            {
                E2E_H5P_CONTENT_HOST: h5p.host,
                E2E_H5P_SAMPLE: h5p.sample,
                E2E_H5P_CERTIFICATE_PIN: h5p.certificatePin,
            },
            65 * 60 * 1000 * browserProjects.length,
        );
        // The required parallel Typecheck gate covers these exact source bytes.
        await step("Production build", "npx", ["--no-install", "vite", "build"]);
        // The test supervisor serves the built artifact from a separate, owned preview.
        await step("Start built PWA", process.execPath, [
            "scripts/runtime-test-preview.mjs",
            "start",
        ]);
        const pwaOptions = {E2E_PWA: "1", E2E_BASE_URL: "http://127.0.0.1:4273"};
        await browserStage(
            "pwa",
            "PWA, offline shell and absence of private caches",
            ["tests/e2e/pwa.spec.ts"],
            pwaOptions,
        );
        if (includeWebKit)
            await browserStage(
                "pwa-webkit",
                "WebKit PWA, offline navigation and private cache boundaries",
                ["tests/e2e/pwa.spec.ts"],
                pwaOptions,
                1200000,
                ["desktop-webkit"],
            );
    }
} catch (error) {
    failure = error;
    privateWrite(
        join(artifacts, "RESULT.txt"),
        `FAIL\nPhase: ${phase.phase}\n${error.message}\n`,
    );
} finally {
    try {
        await h5p?.close();
    } catch (error) {
        failure ??= error;
    }
    if (localDockerReady) {
        if (env.PORTAL_TEST_DB_TEMPLATE) {
            try {
                await command(
                    process.execPath,
                    ["scripts/testing/prepare-database-template.mjs", "--drop"],
                    {cwd: scratch, env, quiet: true, timeoutMs: 30000},
                );
            } catch (error) {
                failure ??= error;
            }
        }
        if (phase.browser) {
            try {
                await command(
                    process.execPath,
                    ["scripts/runtime-test-preview.mjs", "stop"],
                    {cwd: scratch, env, quiet: true, timeoutMs: 20000},
                );
            } catch {
                /* not started */
            }
        }
        try {
            await command(process.execPath, ["scripts/runtime-cli.mjs", "stop"], {
                cwd: scratch,
                env,
                quiet: true,
                timeoutMs: 180000,
            });
        } catch (error) {
            failure ??= error;
        }
        // This specific randomly-named test stack is disposable. No dev or unrelated project is stopped.
        try {
            await command(
                join(root, "node_modules/.bin/supabase"),
                ["stop", "--project-id", project, "--no-backup"],
                {cwd: scratch, env, quiet: true, timeoutMs: 180000},
            );
        } catch (error) {
            failure ??= error;
        }
    }
    try {
        for (const name of [
            ...(phase.browser ? ["playwright-report", "test-results"] : []),
            ...(phase.system ? ["coverage"] : []),
        ])
            if (existsSync(join(scratch, name)))
                cpSync(join(scratch, name), join(artifacts, name), {recursive: true});
        if (phase.browser && existsSync(join(scratch, ".local/browser")))
            cpSync(join(scratch, ".local/browser"), join(artifacts, "browser"), {
                recursive: true,
            });
        if (phase.browser && existsSync(join(scratch, ".local/screenshots")))
            cpSync(
                join(scratch, ".local/screenshots"),
                join(artifacts, "screenshots"),
                {
                    recursive: true,
                },
            );
        if (existsSync(join(scratch, ".local/runtime.log")))
            cpSync(join(scratch, ".local/runtime.log"), join(artifacts, "runtime.log"));
    } catch (copyError) {
        failure ??= copyError;
    } finally {
        rmSync(runDirectory, {recursive: true, force: true});
        releaseSharedLock();
        process.removeListener("SIGINT", cancel);
        process.removeListener("SIGTERM", cancel);
    }
}
// A cancellation during bounded cleanup must not turn a partial run into PASS.
if (cancellation.signal.aborted)
    failure ??= new Error(`Isolated ${phase.phase} acceptance was cancelled.`);
if (failure) {
    evidence.status = "failed";
    evidence.completedAt = new Date().toISOString();
    saveEvidence();
    if (process.env.GITHUB_ACTIONS === "true") {
        // Publish stage labels and source spec filenames, never child output or raw errors.
        const failedStages = evidence.stages
            .filter(({status}) => status === "failed")
            .map(({label}) => label);
        const detail = failedStages.join(", ") || "setup, reporting, or cleanup";
        const message = `Isolated ${phase.phase} acceptance failed: ${detail}`
            .replaceAll("%", "%25").replaceAll("\r", "%0D").replaceAll("\n", "%0A");
        console.log(`::error::${message}`);
        const failedSpecs = new Set(
            Object.values(evidence.browsers).flatMap(({workflows = []}) =>
                workflows
                    .filter(({file, status}) => status === "failed" &&
                        /^[a-z0-9_-]+\.spec\.ts$/i.test(file))
                    .map(({file}) => file),
            ),
        );
        for (const file of failedSpecs)
            console.log(`::error file=tests/e2e/${file}::Isolated browser spec failed.`);
    }
    privateWrite(
        join(artifacts, "RESULT.txt"),
        `FAIL\nPhase: ${phase.phase}\n${failure.message}\n`,
    );
    console.error(`Isolated test failed. Report: .local/tests/${run}/RESULT.txt`);
    throw failure;
}
evidence.status = "passed";
evidence.completedAt = new Date().toISOString();
saveEvidence();
privateWrite(
    join(artifacts, "RESULT.txt"),
    `PASS\nPhase: ${phase.phase}\nStages: ${phase.stages.join(", ")}\n${phase.externalGates.length ? `Delegated required gates: ${phase.externalGates.join(", ")}\n` : ""}${phase.phase === "system" ? "Browser/build/PWA acceptance was not run in this phase.\n" : phase.phase === "browser" ? "System SQL/API/Edge/operational acceptance was not run in this phase.\n" : phase.externalGates.length ? "Selected phase acceptance passed; delegated CI gates are listed above.\n" : "Complete local acceptance.\n"}Project: ${project}\nCompleted: ${new Date().toISOString()}\nDevelopment database and object volumes were not targeted.\n`,
);
console.log(
    phase.phase === "all" && phase.externalGates.length === 0
        ? `\nAll isolated checks and cleanup passed. Report: .local/tests/${run}/RESULT.txt`
        : `\nIsolated ${phase.phase} acceptance and cleanup passed${phase.externalGates.length ? `; delegated required gates: ${phase.externalGates.join(", ")}` : "; other acceptance phases are not claimed"}. Report: .local/tests/${run}/RESULT.txt`,
);
