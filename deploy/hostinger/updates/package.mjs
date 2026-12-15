/**
 * Build a verifiable CMS development release from one tracked commit. Validate
 * allowed paths, exact file/migration hashes, public build values and pinned
 * images; worker artifacts retain locked dependencies and license evidence.
 */
import {compatibilityContracts} from "../../../scripts/revamp/generate-portal-registry.mjs";
import {installedHistory, matchesInstalledInventory, migrationSources, storageOnlyHistory, storageOnlyMode} from "../../../scripts/migration-history.mjs";
import {execFileSync} from "node:child_process";
import {createHash} from "node:crypto";
import {closeSync, constants, existsSync, fchmodSync, fstatSync, fsyncSync, linkSync, lstatSync, mkdirSync, mkdtempSync, openSync, readdirSync, readFileSync, readSync, realpathSync, rmSync, writeFileSync,} from "node:fs";
import {dirname, join, relative, resolve, sep} from "node:path";
import {fileURLToPath} from "node:url";
import {isBuiltin} from "node:module";

export const REPOSITORY =
    "Luminovia-Training-Consulting/Luminovia-Management-Tool";
export const API_URL = "https://cms.luminovia.org/backend";
const SHA = /^[0-9a-f]{40}$/;
const IMMUTABLE_IMAGE = /^[a-z0-9][a-z0-9._/:+-]*@sha256:[0-9a-f]{64}$/;
const MAX_FILE_BYTES = 64 * 1024 * 1024;
const MAX_TOTAL_BYTES = 512 * 1024 * 1024;
const PG_PROOF = "deploy/hostinger/selfhost/postgres-candidate-proof.json";
const PG_IMAGE = /^supabase\/postgres:17\.\d+\.\d+\.\d+@sha256:[a-f0-9]{64}$/;
const SKIP_SOURCE =
    /(?:^|\/)(?:tests?|__tests__|fixtures|node_modules|\.git|\.local|private)(?:\/|$)|(?:_test\.ts|\.test\.[cm]?[jt]sx?)$/;
const LEGACY_RUNTIME_INPUTS = new Set([
    "scripts/mail-relay.py",
    "deploy/hostinger/supabase/upstream/volumes/functions/deno.jsonc",
]);
const REQUIRED_FILES = [
    "deploy/hostinger/Caddyfile",
    "deploy/hostinger/compose.yml",
    "deploy/hostinger/instance.json",
    "deploy/hostinger/selfhost/compose.yml",
    "deploy/hostinger/selfhost/compose.native.yml",
    "deploy/hostinger/selfhost/postgres-upgrade-provenance.json",
    "deploy/hostinger/supabase/images.lock.json",
    "deploy/hostinger/supabase/upstream-provenance.json",
    "deploy/hostinger/supabase/UPSTREAM_LICENSE",
    "deploy/hostinger/updates/updater.py",
    "deploy/hostinger/updates/luminovia-update.service",
    "deploy/hostinger/updates/luminovia-update.timer",
    "deploy/hostinger/maintenance/pg_preflight.py",
    "deploy/hostinger/maintenance/atomic_recovery.py",
    "deploy/hostinger/maintenance/configure-os-daily.sh",
    "deploy/hostinger/backups/complete_backup.py",
    "deploy/hostinger/backups/database-summary.sql",
    "deploy/hostinger/backups/extension-recovery.json",
];
const OPTIONAL_FILES = [
    "deploy/hostinger/reset-live.py",
    "deploy/hostinger/luminovia-web-reset.socket",
    "deploy/hostinger/luminovia-web-reset@.service",
    PG_PROOF,
    "deploy/hostinger/backups/luminovia-complete-backup.service",
    "deploy/hostinger/backups/luminovia-complete-backup.timer",
    "deploy/hostinger/maintenance/deployment_monitor.py",
    "deploy/hostinger/maintenance/luminovia-deployment-monitor.service",
    "deploy/hostinger/maintenance/luminovia-deployment-monitor.timer",
];
const WORKER_FILES = [
    ...["notification-mail", "notification-push"].flatMap((kind) => [
        `deploy/hostinger/${kind}/luminovia-${kind}.service`,
        `deploy/hostinger/${kind}/luminovia-${kind}.timer`,
        `deploy/hostinger/${kind}/worker.env.example`,
    ]),
];

// The finite worker has no proxy option. Excluding an unused optional proxy
// implementation avoids native Kerberos/runtime npm dependencies. Standard
// web-push encryption/VAPID/request generation remain the exact locked source.
const BUILD_PUSH = String.raw`
import {rolldown} from 'rolldown';
const bundle=await rolldown({input:'scripts/notification-push-worker.mjs',preserveEntrySignatures:'strict',platform:'node',external:id=>id.startsWith('node:'),plugins:[{name:'luminovia-no-proxy',resolveId(id){if(id==='https-proxy-agent')return '\0luminovia-no-proxy';},load(id){if(id==='\0luminovia-no-proxy')return 'export class HttpsProxyAgent { constructor() { throw new Error("Proxy support is disabled in the finite Luminovia worker"); } }';}}]});
try{const result=await bundle.generate({format:'esm',codeSplitting:false,comments:false,legalComments:'none'});if(result.output.length!==1||result.output[0].type!=='chunk')throw new Error('single_worker_chunk_required');const chunk=result.output[0];process.stdout.write(JSON.stringify({code:chunk.code,exports:chunk.exports,modules:Object.keys(chunk.modules),imports:chunk.imports,dynamicImports:chunk.dynamicImports}));}finally{await bundle.close();}
`;

/** Open a worker input once and validate/read that descriptor, never a checked
 * path again. Nonblocking/no-follow opens reject links and cannot hang on FIFOs;
 * the finite read and post-read metadata check reject replacement/in-place edits.
 */
function readWorkerInput(path) {
    if (
        !Number.isInteger(constants.O_NOFOLLOW) ||
        !Number.isInteger(constants.O_NONBLOCK)
    )
        throw new Error("Secure worker input descriptor flags are unavailable.");
    const descriptor = openSync(
        path,
        constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK,
    );
    try {
        const before = fstatSync(descriptor, {bigint: true});
        if (!before.isFile() || before.size > BigInt(MAX_FILE_BYTES))
            throw new Error("Worker input must be a bounded regular file.");
        const size = Number(before.size);
        const bytes = Buffer.alloc(size + 1);
        let count = 0;
        while (count < bytes.length) {
            const received = readSync(
                descriptor,
                bytes,
                count,
                bytes.length - count,
                null,
            );
            if (!received) break;
            count += received;
        }
        const after = fstatSync(descriptor, {bigint: true});
        if (
            count !== size ||
            after.size !== before.size ||
            after.mtimeNs !== before.mtimeNs ||
            after.ctimeNs !== before.ctimeNs
        )
            throw new Error("Worker input changed while reading.");
        return bytes.subarray(0, count);
    } finally {
        closeSync(descriptor);
    }
}

/** Bundle only reviewed worker paths; runtime imports and provenance fail closed. */
function workerArtifacts(sourceRoot, tracked) {
    const sourceNames = [
        "scripts/notification-push-worker.mjs",
        "scripts/notification-mail-worker.py",
        "scripts/mail-relay.py",
        "package-lock.json",
        "package.json",
    ];
    const sources = sourceNames.map((path) => {
        plainFile(join(sourceRoot, path), sourceRoot);
        if (tracked && !tracked.has(path))
            throw new Error("Worker source is not tracked by release commit.");
        return {path, sha256: hash(readWorkerInput(join(sourceRoot, path)))};
    });
    const lock = JSON.parse(
        readWorkerInput(join(sourceRoot, "package-lock.json")).toString("utf8"),
    );
    if (lock.packages?.["node_modules/web-push"]?.version !== "4.0.0")
        throw new Error("Reviewed exact web-push lock version required.");
    const generated = JSON.parse(
        execFileSync(process.execPath, ["--input-type=module", "-e", BUILD_PUSH], {
            cwd: sourceRoot,
            stdio: ["ignore", "pipe", "pipe"],
            maxBuffer: MAX_FILE_BYTES,
            timeout: 60000,
        }).toString(),
    );
    if (
        !generated.code ||
        generated.imports.some((name) => !isBuiltin(name)) ||
        generated.dynamicImports.length
    )
        throw new Error("Push worker must be standalone with Node builtins only.");
    const artifacts = new Map();
    const dependencies = new Map();
    for (const module of generated.modules) {
        if (module.startsWith("\0")) continue;
        const normalized = module.split(sep).join("/");
        const marker = normalized.lastIndexOf("/node_modules/");
        if (marker < 0) {
            if (
                realpathSync(module) !==
                realpathSync(join(sourceRoot, "scripts/notification-push-worker.mjs"))
            )
                throw new Error("Unexpected worker source module.");
            continue;
        }
        const suffix = normalized.slice(marker + 14),
            segments = suffix.split("/"),
            name = segments[0].startsWith("@")
                ? segments.slice(0, 2).join("/")
                : segments[0];
        const packageRoot = normalized.slice(0, marker + 14) + name;
        const metadata = JSON.parse(
            readWorkerInput(join(packageRoot, "package.json")).toString("utf8"),
        );
        const candidates = Object.entries(lock.packages ?? {}).filter(
            ([path, value]) =>
                (path === `node_modules/${name}` ||
                    path.endsWith(`/node_modules/${name}`)) &&
                value.version === metadata.version,
        );
        if (
            metadata.name !== name ||
            !candidates.length ||
            !candidates[0][1].integrity ||
            new Set(candidates.map(([, item]) => item.integrity)).size !== 1
        )
            throw new Error("Worker dependency is missing exact lock integrity.");
        let record = dependencies.get(name);
        if (!record) {
            record = {
                name,
                version: metadata.version,
                integrity: candidates[0][1].integrity,
                license: metadata.license,
                modules: [],
            };
            dependencies.set(name, record);
            const licenses = readdirSync(packageRoot).filter((file) =>
                /^(?:licen[cs]e|copying|copyright)(?:[.-].*)?$/i.test(file),
            );
            if (!licenses.length && name === "http_ece") {
                const fallback =
                    "deploy/hostinger/notification-push/licenses/http_ece-LICENSE.txt";
                plainFile(join(sourceRoot, fallback), sourceRoot);
                if (tracked && !tracked.has(fallback))
                    throw new Error("Worker license fallback is not tracked.");
                const bytes = readWorkerInput(join(sourceRoot, fallback));
                if (
                    hash(bytes) !==
                    "717363ac0c7f0883042868db171cfed1f4b423119249eac9bce5131291017ea8"
                )
                    throw new Error("Reviewed http_ece license source differs.");
                artifacts.set(fallback, bytes);
                record.licenseSource =
                    "https://raw.githubusercontent.com/martinthomson/encrypted-content-encoding/v1.2.1/LICENSE";
            } else if (!licenses.length)
                throw new Error("Worker dependency license is missing.");
            for (const file of licenses) {
                const licensePath = join(packageRoot, file);
                artifacts.set(
                    `deploy/hostinger/notification-push/licenses/${name.replaceAll("/", "_")}-${file.replaceAll(" ", "_")}`,
                    readWorkerInput(licensePath),
                );
            }
        }
        record.modules.push({
            path: relative(packageRoot, module).split(sep).join("/"),
            sha256: hash(readWorkerInput(module)),
        });
    }
    const toolRoot = realpathSync(join(sourceRoot, "node_modules/rolldown"));
    const tool = JSON.parse(
        readWorkerInput(join(toolRoot, "package.json")).toString("utf8"),
    );
    if (tool.version !== lock.packages?.["node_modules/rolldown"]?.version)
        throw new Error("Worker bundler differs from lockfile.");
    artifacts.set(
        "deploy/hostinger/notification-push/licenses/rolldown-LICENSE",
        readWorkerInput(join(toolRoot, "LICENSE")),
    );
    artifacts.set(
        "deploy/hostinger/notification-push/worker.mjs",
        Buffer.from(generated.code),
    );
    // The sibling CLI imports this exact standalone bundle. Its entrypoint
    // guard prevents the push poller from starting when the module is imported.
    const webhookPath = "scripts/company-course-webhook-worker.mjs";
    if (tracked?.has(webhookPath) || existsSync(join(sourceRoot, webhookPath))) {
        plainFile(join(sourceRoot, webhookPath), sourceRoot);
        if (tracked && !tracked.has(webhookPath))
            throw new Error("Webhook worker source is not tracked by release commit.");
        const bytes = readWorkerInput(join(sourceRoot, webhookPath));
        const source = bytes.toString("utf8");
        const local = 'from "./notification-push-worker.mjs"';
        if (source.split(local).length !== 2 ||
            !["publicAddress", "readWorkerResponse", "nativeWebhookRpc"].every(
                (name) => generated.exports.includes(name)))
            throw new Error("Webhook worker import does not match the reviewed push bundle.");
        const worker = source.replace(local, 'from "../notification-push/worker.mjs"');
        artifacts.set("deploy/hostinger/company-course-webhook/worker.mjs", Buffer.from(worker));
        sources.push({path: webhookPath, sha256: hash(bytes)});
    }
    artifacts.set(
        "deploy/hostinger/notification-push/provenance.json",
        Buffer.from(
            JSON.stringify(
                {
                    schemaVersion: 1,
                    format: "luminovia-standalone-push-worker-v1",
                    sources,
                    tool: {
                        name: tool.name,
                        version: tool.version,
                        integrity: lock.packages["node_modules/rolldown"].integrity,
                    },
                    proxySupport: false,
                    imports: generated.imports,
                    dependencies: [...dependencies.values()]
                        .sort((a, b) => a.name.localeCompare(b.name))
                        .map((record) => ({
                            ...record,
                            modules: record.modules.sort((a, b) =>
                                a.path.localeCompare(b.path),
                            ),
                        })),
                    bundleSha256: hash(Buffer.from(generated.code)),
                },
                null,
                2,
            ) + "\n",
        ),
    );
    for (const source of sources)
        if (hash(readWorkerInput(join(sourceRoot, source.path))) !== source.sha256)
            throw new Error("Worker source changed during packaging.");
    return artifacts;
}

// Fixed, opt-in KVM1 artifacts. Never accept a caller-supplied binary,
// build directory, Cargo options, or artifacts from another Actions run.
const RUST_TOOLCHAIN = "1.100.1";
const RUST_TARGET = "x86_64-unknown-linux-gnu";
const RUST_FEATURES = ["calendar-api", "finance-db"];
// Keep the five systemd binaries and their mount unchanged. Removal-auth keeps
// its separate fixed destination outside that shared directory.
// These are staged with checksums, never activated by the build.
const FINANCE_TOOLS = new Map([
    ["luminovia-removal-auth", "removalAuth"],
    ["luminovia-website-enquiry", "websiteEnquiry"],
    ["luminovia-notices", "notices"],
    ["luminovia-push", "pushDelivery"],
    ["luminovia-webhook", "webhook"],
]);
const RELEASE_CHECK = "luminovia-release-check";
const RELEASE_CHECK_PATH = "deploy/hostinger/updates/luminovia-release-check";
const RUST_BINS = [
    "luminovia-academy",
    "luminovia-api",
    "luminovia-maintenance",
    "luminovia-reader",
    "luminovia-worker",
];
const RUST_OPTIONAL_FILES = [
    "deploy/hostinger/finance/managed-runtime.conf",
    "deploy/hostinger/finance/luminovia-maintenance.service",
    "deploy/hostinger/finance/luminovia-maintenance.timer",
    "deploy/hostinger/finance/luminovia-publication.service",
    "deploy/hostinger/finance/luminovia-publication.timer",
    "deploy/hostinger/finance/luminovia-alerts.service",
    "deploy/hostinger/finance/luminovia-alerts.timer",
    "deploy/hostinger/finance/luminovia-auth-events.service",
    "deploy/hostinger/finance/luminovia-auth-events.timer",
    "deploy/hostinger/finance/course-start-alerts.md",
    "deploy/hostinger/finance/luminovia-finance.service",
    "deploy/hostinger/finance/luminovia-finance-proxy.service",
    "deploy/hostinger/finance/luminovia-finance-proxy.socket",
    "deploy/hostinger/finance/luminovia-website-enquiry.service",
    "deploy/hostinger/finance/luminovia-website-enquiry.service.d/managed-runtime.conf",
    "deploy/hostinger/finance/luminovia-notices.service",
    "deploy/hostinger/finance/luminovia-notices.timer",
    "deploy/hostinger/finance/luminovia-notices.service.d/managed-runtime.conf",
    "deploy/hostinger/finance/luminovia-push.service",
    "deploy/hostinger/finance/luminovia-push.timer",
    "deploy/hostinger/finance/luminovia-push.service.d/managed-runtime.conf",
    "deploy/hostinger/finance/luminovia-webhook.service",
    "deploy/hostinger/finance/luminovia-webhook.service.d/managed-runtime.conf",
    "deploy/hostinger/finance/luminovia-website-proxy.service",
    "deploy/hostinger/finance/luminovia-website-proxy.socket",
    "deploy/hostinger/finance/luminovia-integration-proxy.service",
    "deploy/hostinger/finance/luminovia-integration-proxy.socket",
    "deploy/hostinger/finance/luminovia-lti-proxy.service",
    "deploy/hostinger/finance/luminovia-lti-proxy.socket",
    "deploy/hostinger/finance/luminovia-worker@launch.service.d/lti.conf",
    "deploy/hostinger/finance/luminovia-login-proxy.service",
    "deploy/hostinger/finance/luminovia-login-proxy.socket",
    "deploy/hostinger/finance/luminovia-invite-http.service",
    "deploy/hostinger/finance/luminovia-invite-http.service.d/creation.conf",
    "deploy/hostinger/finance/luminovia-invite-proxy.service",
    "deploy/hostinger/finance/luminovia-invite-proxy.socket",
    "deploy/hostinger/finance/luminovia-deletions-http.service",
    "deploy/hostinger/finance/luminovia-deletions-proxy.service",
    "deploy/hostinger/finance/luminovia-deletions-proxy.socket",
    "deploy/hostinger/finance/luminovia-worker@entry.service.d/login.conf",
    "deploy/hostinger/finance/luminovia-branding-proxy.service",
    "deploy/hostinger/finance/luminovia-branding-proxy.socket",
    "deploy/hostinger/finance/luminovia-worker@platform.service.d/branding.conf",
    "deploy/hostinger/finance/luminovia-documents-proxy.service",
    "deploy/hostinger/finance/luminovia-documents-proxy.socket",
    "deploy/hostinger/finance/luminovia-worker@files.service.d/documents.conf",
    "deploy/hostinger/finance/luminovia-worker@.service",
    "deploy/hostinger/finance/luminovia-worker@mail.service.d/isolation.conf",
    "deploy/hostinger/finance/luminovia-worker@webhook.service.d/isolation.conf",
    "deploy/hostinger/finance/luminovia-worker@removal.service.d/isolation.conf",
    "deploy/hostinger/finance/luminovia-worker@removal.service.d/account.conf",
    "deploy/hostinger/finance/native-removal-auth.yml",
    "deploy/hostinger/finance/native-compose.yml",
    "deploy/hostinger/finance/native-database.conf",
    "deploy/hostinger/finance/native-database.md",
    "deploy/hostinger/finance/native-database.py",
    "deploy/hostinger/finance/native-database.yml",
    "deploy/hostinger/finance/native-mail.yml",
    "deploy/hostinger/finance/native-mail-admin.yml",
    "deploy/hostinger/finance/luminovia-finance.service.d/mail-admin.conf",
];

function isLinuxX64Pie(data) {
    return Buffer.isBuffer(data) && data.length >= 64 &&
        data.readUInt32BE(0) === 0x7f454c46 && data[4] === 2 && data[5] === 1 &&
        data.readUInt16LE(16) === 3 && data.readUInt16LE(18) === 62;
}

function readRustArtifact(workspace, name) {
    const input = join(workspace, "target", RUST_TARGET, "release", name);
    plainFile(input, workspace);
    const data = readWorkerInput(input);
    if (!isLinuxX64Pie(data))
        throw new Error("Expected an x86-64 Linux PIE executable.");
    return data;
}

// Use only regular files in this commit's backend tree. Even ignored Cargo
// configuration, generated sources and previous target outputs stay outside.
function rustSources(sourceRoot, commit, workspace, crate = "backend") {
    const git = (...args) => execFileSync("/usr/bin/git", ["--no-replace-objects", ...args], {
        cwd: sourceRoot,
        env: {PATH: "/usr/bin:/bin", GIT_CONFIG_NOSYSTEM: "1", HOME: workspace},
        encoding: "utf8",
        stdio: ["ignore", "pipe", "pipe"],
        maxBuffer: 4 * 1024 * 1024,
    });
    const sourceTree = git("rev-parse", "--verify", commit + ":" + crate).trim();
    if (!SHA.test(sourceTree)) throw new Error("Missing backend source tree.");
    const entries = git("ls-tree", "-r", "-z", sourceTree, "--",
        "Cargo.lock", "Cargo.toml", "rust-toolchain.toml", "src", "examples", "tests");
    let cargoLockSha256;
    let bytes = 0;
    for (const entry of entries.split("\0")) {
        if (!entry) continue;
        const match = /^100(?:644|755) blob ([a-f0-9]{40})\t([a-zA-Z0-9_./-]+)$/.exec(entry);
        if (!match) throw new Error("Unexpected backend source entry.");
        const [, oid, name] = match;
        safePath("deploy/hostinger/rust/" + name);
        const input = join(sourceRoot, crate, name);
        plainFile(input, sourceRoot);
        const data = readWorkerInput(input);
        bytes += data.length;
        const blob = createHash("sha1").update("blob " + data.length + "\0").update(data).digest("hex");
        if (blob !== oid || bytes > MAX_FILE_BYTES)
            throw new Error("Rust source does not match the release tree.");
        if (name === "Cargo.lock") cargoLockSha256 = hash(data);
        const output = join(workspace, crate, name);
        mkdirSync(dirname(output), {recursive: true, mode: 0o700});
        writeFileSync(output, data, {flag: "wx", mode: 0o600});
    }
    const pin = readWorkerInput(join(workspace, "backend/rust-toolchain.toml")).toString("utf8");
    if (!cargoLockSha256 || !pin.split("\n").includes('channel = "' + RUST_TOOLCHAIN + '"'))
        throw new Error("Missing reviewed Rust toolchain or lock file.");
    return {sourceTree, cargoLockSha256};
}

// The renderer is a build tool only. Never invoke a candidate server binary.
// Compile the exact tool checkout with its own lockfile in the isolated build.
function renderRuntime(workspace, cargo, build, inputs, nativeCompose) {
    const cwd = join(workspace, COMPOSE_TOOL);
    const tool = {...build, cwd, env: {...build.env, CARGO_PROFILE_DEV_DEBUG: "0"}};
    execFileSync(cargo, ["fetch", "--locked", "--target", RUST_TARGET], tool);
    execFileSync(cargo, ["build", "--frozen", "--target", RUST_TARGET,
        "--bin", "migration-history"], tool);
    const renderer = join(workspace, "target", RUST_TARGET, "debug", "migration-history");
    plainFile(renderer, workspace);
    const profile = inputs.migrations !== undefined ? "mixed" :
        inputs.controller !== undefined ? "storage-edge" : nativeCompose ? "5" : "4";
    const result = execFileSync(renderer, ["release-runtime", profile], {
        ...tool, stdio: ["pipe", "pipe", "pipe"], timeout: 10000,
        input: JSON.stringify(inputs),
    });
    const plan = JSON.parse(result.toString("utf8"));
    const {compose, runtime, owners} = plan;
    if (runtime?.postgresMajor !== 17 || runtime.reviewed !== true || !Array.isArray(runtime.images))
        throw new Error("Missing native runtime inventory.");
    if (profile === "mixed") return {runtime};
    if (profile === "storage-edge") {
        if (!Array.isArray(plan.omit) || owners?.schemaVersion !== (inputs.deliveryOnly ? 2 : 1))
            throw new Error("Missing Edge retirement plan.");
        return plan;
    }
    if (typeof compose !== "string" || !compose.endsWith("\n"))
        throw new Error("Missing rendered Compose input.");
    if (owners?.schemaVersion !== (nativeCompose ? 5 : 4))
        throw new Error("Unverified native package ownership.");
    return {compose: Buffer.from(compose), runtime, owners};
}

const COMPOSE_TOOL = "scripts/revamp/migration-history";
const COMPOSE_FILE = "deploy/hostinger/selfhost/compose.yml";

function rustArtifacts(sourceRoot, commit, deliveryOnly, noEdge, nativeCompose, inputs) {
    if (process.arch !== "x64") throw new Error("KVM1 requires x86-64.");
    const workspace = mkdtempSync("/tmp/luminovia-cargo-");
    try {
        const {sourceTree, cargoLockSha256} = rustSources(sourceRoot, commit, workspace);
        const cargo = execFileSync("rustup", ["which", "--toolchain", RUST_TOOLCHAIN, "cargo"], {
            cwd: workspace, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"],
        }).trim();
        if (!cargo.endsWith("/" + RUST_TOOLCHAIN + "-" + RUST_TARGET + "/bin/cargo"))
            throw new Error("Unexpected Rust toolchain.");
        const toolchain = dirname(cargo);
        const build = {
            cwd: join(workspace, "backend"),
            env: {
                PATH: toolchain + ":/usr/bin:/bin",
                HOME: workspace,
                CARGO_HOME: join(workspace, "cargo"),
                CARGO_TARGET_DIR: join(workspace, "target"),
                CARGO_PROFILE_RELEASE_STRIP: "symbols",
                CARGO_PROFILE_RELEASE_OPT_LEVEL: "s",
                CARGO_INCREMENTAL: "0",
                RUSTFLAGS: "--remap-path-prefix=" + workspace + "=/build --remap-path-prefix=" +
                    dirname(toolchain) + "=/rust -C link-arg=-Wl,--build-id=none",
                SOURCE_DATE_EPOCH: "0",
                LC_ALL: "C",
                TZ: "UTC",
            },
            stdio: ["ignore", "pipe", "pipe"],
            maxBuffer: 4 * 1024 * 1024,
            timeout: 45 * 60 * 1000,
        };
        const version = execFileSync(join(toolchain, "rustc"), ["-vV"], build).toString().split("\n");
        if (!version.includes("release: " + RUST_TOOLCHAIN) || !version.includes("host: " + RUST_TARGET))
            throw new Error("Incompatible KVM1 Rust compiler.");
        const artifacts = new Map();
        let runtime;
        let owners = {schemaVersion: 1};
        let omit = [];
        rustSources(sourceRoot, commit, workspace, COMPOSE_TOOL);
        if (inputs.migrations !== undefined) {
            ({runtime} = renderRuntime(workspace, cargo, build, inputs, nativeCompose));
        } else if (inputs.controller !== undefined) {
            ({omit, runtime, owners} = renderRuntime(workspace, cargo, build, inputs, nativeCompose));
        } else if (noEdge) {
            // All native fragments come from the already Git-verified private
            // backend tree. Never reopen the working copy after compilation.
            const fragment = name => readWorkerInput(join(workspace, "backend/src/bin/maintenance", name));
            const text = name => new TextDecoder("utf-8", {fatal: true}).decode(fragment(name));
            // The Rust worker embeds the reviewed font. Use the same isolated
            // Git inputs for both its digest and the two public notices.
            const pdfAsset = name => readWorkerInput(join(workspace, "backend/src/assets", name));
            inputs.pdfFontSha256 = hash(pdfAsset("DejaVuSans.ttf"));
            for (const name of ["LICENSE-DejaVu.txt", "README.md"]) {
                const destination = "deploy/hostinger/licenses/DejaVu/" + name;
                const bytes = pdfAsset(name);
                if (!bytes.length) throw new Error("Missing PDF font notice.");
                if (name === "LICENSE-DejaVu.txt") inputs.pdfLicenseSha256 = hash(bytes);
                artifacts.set(destination, bytes);
                inputs.paths.push(destination);
            }
            inputs.fragments.push(text("native-relay.yml"));
            if (nativeCompose) {
                inputs.fragments.push(text("native-health.yml"));
                for (const [destination, name] of [
                    ["deploy/hostinger/selfhost/compose.native.yml", "native-gateway.yml"],
                    ["deploy/hostinger/finance/native-mail-admin.yml", "native-mail-admin.yml"],
                ]) {
                    artifacts.set(destination, fragment(name));
                    inputs.paths.push(destination);
                }
            }
            const plan = renderRuntime(workspace, cargo, build, inputs, nativeCompose);
            artifacts.set(COMPOSE_FILE, plan.compose);
            runtime = plan.runtime;
            owners = plan.owners;
        }
        execFileSync(cargo, ["fetch", "--locked", "--target", RUST_TARGET], build);
        const targets = [...RUST_BINS, ...FINANCE_TOOLS.keys()];
        execFileSync(cargo, [
            "build", "--release", "--frozen", "--target", RUST_TARGET,
            "--features", RUST_FEATURES.join(","),
            ...targets.flatMap((name) => ["--bin", name]),
        ], build);

        // Build this offline review utility separately so it does not inherit
        // the five service binaries' calendar/finance feature set.
        execFileSync(cargo, [
            "build", "--release", "--frozen", "--target", RUST_TARGET,
            "--features", "revamp-tools", "--bin", RELEASE_CHECK,
        ], build);

        const binaries = [];
        const financeTools = {};
        const reviewTool = readRustArtifact(workspace, RELEASE_CHECK);
        artifacts.set(RELEASE_CHECK_PATH, reviewTool);
        for (const name of targets) {
            const data = readRustArtifact(workspace, name);
            const path = (FINANCE_TOOLS.has(name) ? "deploy/hostinger/finance/" : "deploy/hostinger/rust/") + name;
            const record = {path, sha256: hash(data), size: data.length};
            if (FINANCE_TOOLS.has(name)) financeTools[FINANCE_TOOLS.get(name)] = record;
            else binaries.push(record);
            artifacts.set(path, data);
        }
        // Read the exact inventory embedded in this commit's reader. Never
        // run the candidate executable or accept selectors from the caller.
        const projections = JSON.parse(readWorkerInput(
            join(workspace, "backend/src/bin/reader/projection-inventory.json"),
        ).toString("utf8"));
        const metadata = Buffer.from(JSON.stringify({
            ...owners, ...(deliveryOnly ? {retirementPlan: "native-delivery-v1"} : {}), commit, toolchain: RUST_TOOLCHAIN, target: RUST_TARGET, projections,
            projectionPlan: "native-projections-v1",
            authEvents: "auth-audit-v1",
            scheduleOwner: "native-schedules-v2",
            ingress: "native-ingress-v1",
            storageBaseline: "storage-d9d0bed6-v1",
            profileHandoff: "reserved-identity-v1",
            xapiIdentity: "operator-xapi-key-v1",
            profile: "release", features: RUST_FEATURES, cargoLockSha256, sourceTree, binaries, ...financeTools,
        }) + "\n");
        if (metadata.length > 16384) throw new Error("Oversized Rust build metadata.");
        artifacts.set("deploy/hostinger/rust/build.json", metadata);
        return {artifacts, runtime, omit};
    } finally {
        rmSync(workspace, {recursive: true, force: true});
    }
}

// Compute a stable SHA-256 digest for the source/artifact comparison.
const hash = (data) => createHash("sha256").update(data).digest("hex");

/** Hash the owned archive descriptor from byte zero. The tar child shares its
 * current offset, so a path reopen or a current-offset read would be incorrect.
 */
function archiveDigest(descriptor) {
    const digest = createHash("sha256");
    const buffer = Buffer.alloc(64 * 1024);
    let position = 0;
    for (; ;) {
        const count = readSync(descriptor, buffer, 0, buffer.length, position);
        if (!count) return digest.digest("hex");
        digest.update(buffer.subarray(0, count));
        position += count;
    }
}

// Limit archive paths to the fixed app allowlist; reject traversal and private checkout paths.
function safePath(name) {
    if (
        !name ||
        name.length > 250 ||
        name.includes("\\") ||
        Array.from(name).some(
            (character) =>
                character.charCodeAt(0) <= 32 || character.charCodeAt(0) === 127,
        ) ||
        name.startsWith("/") ||
        name.split("/").some((part) => !part || part === "." || part === "..") ||
        name.split("/").some((part) => part.startsWith(".env")) ||
        /(?:^|\/)(?:private|\.local|\.git|node_modules)(?:\/|$)/.test(name)
    )
        throw new Error("Unsafe release path.");
    if (
        name !== "scripts/mail-relay.py" &&
        !/^(?:site\/|supabase\/(?:functions|migrations)\/|deploy\/hostinger\/)/.test(name)
    ) {
        throw new Error("Release path is outside the application allowlist.");
    }
}

// Check path components for symlinks and require a regular source file within its size limit.
function plainFile(path, sourceRoot) {
    const rel = relative(sourceRoot, path);
    if (rel === ".." || rel.startsWith(".." + sep) || rel.startsWith(sep)) {
        throw new Error("Source path escapes the checkout.");
    }
    let current = sourceRoot;
    for (const part of rel.split(sep)) {
        current = join(current, part);
        if (lstatSync(current).isSymbolicLink())
            throw new Error("Release source contains a symbolic link.");
    }
    const info = lstatSync(path);
    if (!info.isFile() || info.size > MAX_FILE_BYTES)
        throw new Error("Invalid release file.");
    return info;
}

// Collect only allowed files from an approved source tree and reject duplicate archive destinations.
function collectTree(
    sourceRoot,
    sourceDirectory,
    targetDirectory,
    collected,
    skipTests = false,
) {
    const directory = join(sourceRoot, sourceDirectory);
    if (!existsSync(directory))
        throw new Error("Required release source directory is missing.");
    if (lstatSync(directory).isSymbolicLink())
        throw new Error("Release source directory is a symbolic link.");
    const visit = (path, suffix) => {
        const info = lstatSync(path);
        if (info.isSymbolicLink())
            throw new Error("Release source contains a symbolic link.");
        if (skipTests && SKIP_SOURCE.test(suffix)) return;
        if (info.isDirectory()) {
            for (const item of readdirSync(path).sort())
                visit(join(path, item), suffix ? suffix + "/" + item : item);
            return;
        }
        const target = targetDirectory + "/" + suffix;
        safePath(target);
        plainFile(path, sourceRoot);
        if (collected.has(target)) throw new Error("Duplicate release path.");
        collected.set(target, path);
    };
    visit(directory, "");
}

// Read each Compose service's immutable digest pin from actual source.
function serviceImages(text) {
    const result = [];
    let service;
    for (const line of text.split("\n")) {
        const key = /^ {2}([a-z][a-z0-9-]*):\s*$/.exec(line);
        if (key) service = key[1];
        const image = /^ {4}image:\s*([^#]+?)\s*$/.exec(line);
        if (image) {
            const value = image[1].replace(/^["']|["']$/g, "");
            if (!service || !IMMUTABLE_IMAGE.test(value))
                throw new Error("Runtime images require immutable digest pins.");
            result.push({service, image: value});
        }
    }
    return result;
}

// Only older, partial compatibility proofs require the original SQL bytes.
// A proof of the exact installed inventory can use the pinned metadata.
function releaseHistory(root, tracked, baseline, storageOnly) {
    if (storageOnly) return storageOnlyHistory(root, tracked, baseline);
    if (baseline === undefined) return migrationSources(root, tracked);
    const file = join(root, PG_PROOF);
    if (existsSync(file)) {
        plainFile(file, root);
        const proof = JSON.parse(readWorkerInput(file).toString("utf8"));
        if (!matchesInstalledInventory(proof.migrationInventory))
            return migrationSources(root, tracked);
    }
    return installedHistory(root, tracked, baseline);
}

// Bind the expected service inventory and PostgreSQL proof to exact release migrations.
function legacyRuntimeMetadata(sourceRoot, migrations, installedInventory) {
    const images = [
        ...serviceImages(
            readFileSync(
                join(sourceRoot, "deploy/hostinger/selfhost/compose.yml"),
                "utf8",
            ),
        ),
        ...serviceImages(
            readFileSync(join(sourceRoot, "deploy/hostinger/compose.yml"), "utf8"),
        ),
    ].sort((a, b) => a.service.localeCompare(b.service));
    const expected = [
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
    if (
        JSON.stringify(images.map((item) => item.service).sort()) !==
        JSON.stringify(expected)
    ) {
        throw new Error("The reviewed runtime service set changed.");
    }
    const database = images.find((item) => item.service === "db").image;
    const major = /^supabase\/postgres:(\d+)\./.exec(database)?.[1];
    if (major !== "17")
        throw new Error(
            "PostgreSQL major upgrades require a separate reviewed procedure.",
        );
    const provenance = JSON.parse(
        readFileSync(
            join(
                sourceRoot,
                "deploy/hostinger/selfhost/postgres-upgrade-provenance.json",
            ),
            "utf8",
        ),
    );
    const required = [
        "candidateRestorePassed",
        "migrationSourcesExact",
        "roleAndMembershipExact",
        "persistentFilesExact",
    ];
    const manual =
        provenance.schemaVersion === 1 &&
        provenance.reviewed === true &&
        provenance.targetImage === database &&
        provenance.validation?.helperSelfTestPassed === true &&
        required.every((field) => provenance[field] === true);
    let generated = false;
    if (existsSync(join(sourceRoot, PG_PROOF))) {
        const proof = JSON.parse(readFileSync(join(sourceRoot, PG_PROOF), "utf8"));
        const inventory = migrations
            .map(({path, sha256}) => ({path, sha256}))
            .sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
        // A completed image-upgrade proof remains valid when later application
        // migrations append to its byte-exact history. Fresh image promotion still
        // requires a proof of the complete candidate inventory.
        const proven = proof.migrationInventory;
        const unchangedPrefix = installedInventory
            ? matchesInstalledInventory(proven)
            : Array.isArray(proven) &&
            proven.length > 0 &&
            proven.length <= inventory.length &&
            proven.every(
                (entry, index) =>
                    entry !== null &&
                    typeof entry === "object" &&
                    JSON.stringify(Object.keys(entry).sort()) ===
                    JSON.stringify(["path", "sha256"]) &&
                    entry.path === inventory[index].path &&
                    entry.sha256 === inventory[index].sha256,
            );
        generated =
            proof.schemaVersion === 1 &&
            proof.postgresMajor === 17 &&
            proof.requiresLiveDataPreflight === true &&
            typeof proof.sourceCommit === "string" &&
            SHA.test(proof.sourceCommit) &&
            PG_IMAGE.test(proof.sourceImage ?? "") &&
            PG_IMAGE.test(proof.targetImage ?? "") &&
            proof.sourceImage !== proof.targetImage &&
            proof.targetImage === database &&
            unchangedPrefix &&
            proof.migrationInventorySha256 === hash(JSON.stringify(proven)) &&
            proof.validation?.kind === "isolated-selfhost-upgrade-fixture" &&
            [
                "passed",
                "migrationSourcesExact",
                "existingCredentialsAndFileExact",
                "roleAndMembershipExact",
            ].every((field) => proof.validation[field] === true);
        if (!generated)
            throw new Error(
                "PostgreSQL candidate proof lacks exact completed compatibility evidence.",
            );
    }
    if (!manual && !generated)
        throw new Error(
            "Database image lacks matching completed compatibility evidence.",
        );
    return {
        postgresMajor: 17,
        reviewed: true,
        images,
        ...(generated
            ? {requiresLiveDataPreflight: true, postgresCandidateProof: PG_PROOF}
            : {}),
    };
}

// Reject known server-secret patterns before including content in a distributable release.
function assertNoCredentials(data, source, publicKey, forbiddenValues) {
    const text = data.toString("utf8");
    if (
        forbiddenValues.some((value) => value && data.includes(Buffer.from(value)))
    ) {
        throw new Error("A private credential value appears in release content.");
    }
    if (
        /sb_secret_[A-Za-z0-9_-]{16,}/.test(text) ||
        /-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----/.test(text)
    ) {
        throw new Error("Release content contains a secret-key value.");
    }
    for (const assignment of text.matchAll(
        /(?:SUPABASE_SERVICE_ROLE_KEY|SUPABASE_SECRET_KEY|POSTGRES_PASSWORD|JWT_SECRET)["']?\s*[:=]\s*(?:"([^"\r\n]+)"|'([^'\r\n]+)'|([^\s#"'`]+))/g,
    )) {
        const value = assignment[1] ?? assignment[2] ?? assignment[3];
        if (value.length >= 12 && !value.startsWith("${")) {
            throw new Error(
                "Release content contains a literal server credential assignment.",
            );
        }
    }
    for (const match of text.matchAll(
        /eyJ[A-Za-z0-9_-]+\.([A-Za-z0-9_-]+)\.[A-Za-z0-9_-]+/g,
    )) {
        let payload;
        try {
            payload = JSON.parse(Buffer.from(match[1], "base64url").toString());
        } catch {
            continue;
        }
        if (payload.role === "service_role")
            throw new Error("Release content contains a service-role token.");
    }
    if (
        source.startsWith("site/") &&
        text.includes("VITE_SUPABASE_PUBLISHABLE_KEY=")
    ) {
        throw new Error("Frontend output contains an environment file.");
    }
    if (source.startsWith("site/") && publicKey.startsWith("sb_secret_"))
        throw new Error("Secret key cannot be public build configuration.");
}

// Validate build configuration, source inventory and runtime contract before creating the manifest/archive.
export function createRelease(options) {
    const sourceRoot = realpathSync(resolve(options.sourceRoot ?? "."));
    const output = resolve(options.outputDirectory);
    const commit = options.commit;
    const rust = process.env.PORTAL_RUST_PACKAGE === "1";
    const storageOnly = storageOnlyMode();
    const ltiIngress = process.env.PORTAL_RUST_LTI_INGRESS ?? "0";
    const ltiFullIngress = process.env.PORTAL_RUST_LTI_FULL_INGRESS ?? "0";
    if (!["0", "1"].includes(ltiIngress) || !["0", "1"].includes(ltiFullIngress))
        throw new Error("PORTAL_RUST_LTI_INGRESS and PORTAL_RUST_LTI_FULL_INGRESS must be 0 or 1.");
    if (ltiFullIngress === "1" && (ltiIngress !== "1" || !storageOnly))
        throw new Error("Native LTI full ingress requires LTI ingress and storage-only mode.");
    const documentsIngress = process.env.PORTAL_RUST_DOCUMENTS_INGRESS ?? "0";
    if (!['0', '1'].includes(documentsIngress))
        throw new Error("PORTAL_RUST_DOCUMENTS_INGRESS must be 0 or 1.");
    if (documentsIngress === "1" && !storageOnly)
        throw new Error("Native documents ingress requires storage-only mode.");
    const brandingIngress = process.env.PORTAL_RUST_BRANDING_INGRESS ?? "0";
    if (!["0", "1"].includes(brandingIngress)) throw new Error("PORTAL_RUST_BRANDING_INGRESS must be 0 or 1.");
    if (brandingIngress === "1" && (documentsIngress !== "1" || (process.env.PORTAL_RUST_UPLOADS_INGRESS ?? "0") !== "1" || !storageOnly))
        throw new Error("Native branding ingress requires documents, uploads, and storage-only mode.");
    const accountInvitesIngress = process.env.PORTAL_RUST_ACCOUNT_INVITES_INGRESS ?? "0";
    const inviteIngress = process.env.PORTAL_RUST_INVITE_INGRESS ?? "0";
    if (!["0", "1"].includes(accountInvitesIngress))
        throw new Error("PORTAL_RUST_ACCOUNT_INVITES_INGRESS must be 0 or 1.");
    if (accountInvitesIngress === "1" && (inviteIngress !== "1" || !storageOnly))
        throw new Error("Native account invitation ingress requires invite ingress and storage-only mode.");
    const accountCreateIngress = process.env.PORTAL_RUST_ACCOUNT_CREATE_INGRESS ?? "0";
    if (!["0", "1"].includes(accountCreateIngress))
        throw new Error("PORTAL_RUST_ACCOUNT_CREATE_INGRESS must be 0 or 1.");
    if (accountCreateIngress === "1" && (accountInvitesIngress !== "1" || inviteIngress !== "1" ||
        process.env.PORTAL_RUST_ENTRY_WORKER !== "1" || !storageOnly))
        throw new Error("Native account creation ingress requires account invitation ingress, invite ingress, the entry worker and storage-only mode.");
    const deletionsIngress = process.env.PORTAL_RUST_DELETIONS_INGRESS ?? "0";
    if (!["0", "1"].includes(deletionsIngress))
        throw new Error("PORTAL_RUST_DELETIONS_INGRESS must be 0 or 1.");
    if (deletionsIngress === "1" && (!storageOnly || process.env.PORTAL_RUST_REMOVAL_WORKER !== "1" ||
        process.env.PORTAL_RUST_REMOVAL_ACCOUNT !== "1"))
        throw new Error("Native deletions ingress requires storage-only mode, the removal worker and removal account support.");
    const deliverySetting = process.env.PORTAL_RUST_DELIVERY_ONLY ?? "0";
    if (deliverySetting !== "0" && deliverySetting !== "1")
        throw new Error("PORTAL_RUST_DELIVERY_ONLY must be 0 or 1.");
    const deliveryOnly = deliverySetting === "1";
    const edgeSetting = process.env.PORTAL_RUST_NO_EDGE ?? "0";
    if (!["0", "1"].includes(edgeSetting))
        throw new Error("PORTAL_RUST_NO_EDGE must be 0 or 1.");
    const noEdge = edgeSetting === "1";
    const composeMode = process.env.PORTAL_RUST_NATIVE_COMPOSE ?? "0";
    if (!["0", "1"].includes(composeMode))
        throw new Error("PORTAL_RUST_NATIVE_COMPOSE must be 0 or 1.");
    const nativeCompose = composeMode === "1";
    if (nativeCompose && !noEdge)
        throw new Error("Native Compose requires the Edge-free release profile.");
    if (noEdge && !deliveryOnly)
        throw new Error("An Edge-free release requires native delivery.");
    if (deliveryOnly && !storageOnly)
        throw new Error("Native delivery-only packaging requires storage-only mode.");
    if (storageOnly && (!rust || options.installedBaseline !== "d9d0bed6"))
        throw new Error("Storage-only packaging requires native binaries and the verified KVM baseline.");
    if (rust && (options.verifyGit === false || sourceRoot !== realpathSync(".")))
        throw new Error("Native packaging requires the verified checkout.");
    const publicKey = options.publicConfig?.publishableKey;
    if (!SHA.test(commit ?? ""))
        throw new Error("Expected an exact lowercase 40-character source commit.");
    if (
        options.publicConfig?.apiUrl !== API_URL ||
        typeof publicKey !== "string" ||
        !/^sb_publishable_[A-Za-z0-9_-]{20,}$/.test(publicKey)
    ) {
        throw new Error(
            "Expected the CMS public API URL and a publishable browser key.",
        );
    }
    const verifyCheckout = () => {
        if (options.verifyGit === false) return;
        const actual = execFileSync("git", ["rev-parse", "HEAD"], {
            cwd: sourceRoot,
            encoding: "utf8",
            stdio: ["ignore", "pipe", "pipe"],
        }).trim();
        if (actual !== commit)
            throw new Error("Release commit does not match the checked-out source.");
        const dirty = execFileSync(
            "git",
            ["status", "--porcelain", "--untracked-files=no"],
            {cwd: sourceRoot, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"]},
        );
        if (dirty)
            throw new Error("Release source has uncommitted tracked changes.");
    };
    verifyCheckout();
    // Bind the early API checks to the exact bytes staged after compilation.
    const checkedInputs = new Map();
    if (storageOnly) {
        const name = "deploy/hostinger/Caddyfile";
        const gateway = join(sourceRoot, name);
        plainFile(gateway, sourceRoot);
        const input = readWorkerInput(gateway);
        checkedInputs.set(name, input);
    }
    if (!noEdge) {
        for (const [relative, expected] of compatibilityContracts()) {
            const path = join(sourceRoot, relative);
            plainFile(path, sourceRoot);
            const input = readWorkerInput(path);
            if (!input.equals(Buffer.from(expected)))
                throw new Error("Refresh Edge contracts with node scripts/revamp/generate-portal-registry.mjs");
            checkedInputs.set(relative, input);
        }
    }
    const tracked =
        options.verifyGit === false
            ? null
            : new Set(
                execFileSync("git", ["ls-files", "-z"], {
                    cwd: sourceRoot,
                    encoding: "utf8",
                    stdio: ["ignore", "pipe", "pipe"],
                }).split("\0"),
            );
    const collected = new Map();
    collectTree(sourceRoot, "dist", "site", collected);
    if (!noEdge) {
        collectTree(sourceRoot, "supabase/functions", "supabase/functions", collected, true);
    }
    if (!storageOnly) {
        // The deployment mounts only the handler directory. Flatten the
        // shared browser validator into the old path for mixed hosts.
        collected.set("supabase/functions/files/avatar.ts", join(sourceRoot, "src/lib/canonical-png.ts"));
    }
    // Mixed releases retain the PDF bundle and its distribution notices.
    collected.delete("supabase/functions/course-documents/vendor-source.ts");
    const incremental = options.installedBaseline !== undefined;
    const history = releaseHistory(sourceRoot, tracked, options.installedBaseline, storageOnly);
    const prefix = [];
    let installedMigrationPrefix = history.installed;
    if (incremental && !installedMigrationPrefix) {
        for (const [file, bytes] of history.archived) {
            prefix.push({path: "supabase/migrations/" + file, version: file.slice(0, 14), sha256: hash(bytes)});
        }
        // Match the updater's canonical, key-sorted inventory of applied sources.
        const sha256 = hash(JSON.stringify(prefix.map(({version, sha256}) => ({sha256, version}))));
        if (options.installedBaseline !== "d9d0bed6" || prefix.length !== 784 ||
            prefix.at(-1).version !== "20261213161000" ||
            sha256 !== "c2024add8f4ad4d00782487dba8aa62aadd6a9ec53df74dedc50f05004b71110") {
            throw new Error("Unverified installed migration baseline.");
        }
        installedMigrationPrefix = {count: prefix.length, through: prefix.at(-1).version, sha256};
    }
    if (history.loose.length) {
        collectTree(sourceRoot, "supabase/migrations", "supabase/migrations", collected);
    }
    if (!noEdge) collectTree(
        sourceRoot,
        "deploy/hostinger/selfhost/runtime",
        "deploy/hostinger/selfhost/runtime",
        collected,
    );
    collectTree(
        sourceRoot,
        "deploy/hostinger/selfhost/envoy",
        "deploy/hostinger/selfhost/envoy",
        collected,
    );
    collectTree(
        sourceRoot,
        "deploy/hostinger/supabase/upstream/volumes/db",
        "deploy/hostinger/supabase/upstream/volumes/db",
        collected,
        true,
    );
    collectTree(
        sourceRoot,
        "deploy/hostinger/supabase/upstream/volumes/api/envoy",
        "deploy/hostinger/supabase/upstream/volumes/api/envoy",
        collected,
    );
    // Edge-free profiles include the verified Rust maintenance binary.
    // The launcher keeps existing systemd installations working at cutover.
    const monitorSources = new Map([
        ["deploy/hostinger/maintenance/deployment_monitor.py", "deploy/hostinger/maintenance/native-monitor-launcher.py"],
        ["deploy/hostinger/maintenance/luminovia-deployment-monitor.service", "deploy/hostinger/maintenance/luminovia-deployment-monitor-native.service"],
    ]);
    for (const file of noEdge ? REQUIRED_FILES : [...REQUIRED_FILES, ...LEGACY_RUNTIME_INPUTS]) {
        const source = noEdge ? (monitorSources.get(file) ?? file) : file;
        const path = join(sourceRoot, source);
        plainFile(path, sourceRoot);
        safePath(file);
        collected.set(file, path);
    }
    for (const file of rust ? [...OPTIONAL_FILES, ...RUST_OPTIONAL_FILES] : OPTIONAL_FILES) {
        if (!existsSync(join(sourceRoot, file))) continue;
        plainFile(join(sourceRoot, file), sourceRoot);
        safePath(file);
        collected.set(file, join(sourceRoot, file));
    }
    for (const kind of [
        "invite",
        "recovery",
        "authenticator-enrolled",
        "authenticator-unenrolled",
    ]) {
        const source = join(sourceRoot, "supabase/templates/" + kind + ".html");
        plainFile(source, sourceRoot);
        collected.set("deploy/hostinger/mail-templates/" + kind + ".html", source);
    }
    const forbiddenValues = options.forbiddenValues ?? [];
    if (
        !Array.isArray(forbiddenValues) ||
        forbiddenValues.some(
            (value) => typeof value !== "string" || value.length < 8,
        )
    ) {
        throw new Error("Invalid private-value exclusion configuration.");
    }
    mkdirSync(output, {recursive: true, mode: 0o700});
    const archivePath = join(output, "cms-release.tar.gz");
    const manifestPath = join(output, "cms-release.json");
    if (
        process.platform !== "linux" ||
        !Number.isInteger(constants.O_DIRECTORY) ||
        !Number.isInteger(constants.O_NOFOLLOW)
    )
        throw new Error("Secure release output requires Linux descriptor flags.");
    // Bind publication to this directory without following a supplied leaf link.
    // Existing safe directories (including unrelated files) remain supported;
    // never silently chmod a caller's existing directory into a different policy.
    const outputDescriptor = openSync(
        output,
        constants.O_RDONLY | constants.O_DIRECTORY | constants.O_NOFOLLOW,
    );
    let stage;
    let stageEntry;
    let stageDescriptor;
    let archiveDescriptor;
    const files = [];
    let total = 0;
    let configuredBundle = false;
    try {
        const directory = fstatSync(outputDescriptor);
        if (
            !directory.isDirectory() ||
            directory.uid !== process.getuid() ||
            directory.mode & 0o022
        )
            throw new Error(
                "Release output must be an owned directory without shared write access.",
            );
        const target = `/proc/self/fd/${outputDescriptor}`;
        // Preserve the early refusal for existing artifacts. This is only a
        // convenience check: exclusive publication remains authoritative if another
        // writer creates either name while this attempt is generating its package.
        if (
            existsSync(join(target, "cms-release.tar.gz")) ||
            existsSync(join(target, "cms-release.json"))
        )
            throw new Error("Refusing to overwrite an existing release artifact.");
        // A private attempt lives on the output filesystem so exclusive hard-link
        // publication is possible. Neither tar nor failure cleanup uses final names.
        stageEntry = mkdtempSync(join(target, ".luminovia-release-"));
        stageDescriptor = openSync(
            stageEntry,
            constants.O_RDONLY | constants.O_DIRECTORY | constants.O_NOFOLLOW,
        );
        // The child reads through the still-running parent's pinned directory FD;
        // its own close-on-exec descriptor table cannot reinterpret this path.
        stage = `/proc/${process.pid}/fd/${stageDescriptor}`;
        const stagedArchive = join(stage, "cms-release.tar.gz");
        const stagedManifest = join(stage, "cms-release.json");
        if (!deliveryOnly) {
            for (const file of WORKER_FILES) {
                plainFile(join(sourceRoot, file), sourceRoot);
                collected.set(file, join(sourceRoot, file));
            }
            collected.set(
                "deploy/hostinger/notification-mail/worker.py",
                join(sourceRoot, "scripts/notification-mail-worker.py"),
            );
        }
        const generated = deliveryOnly ? new Map() : workerArtifacts(sourceRoot, tracked);
        let nativeRuntime;
        const runtimeInputs = {fragments: [], installed: history.installed};
        if (rust) {
            // Bind the Rust decision to the exact web and proof bytes staged below.
            const reviewedBytes = (name) => {
                if (!tracked.has(name) || !collected.has(name))
                    throw new Error("Missing native runtime input.");
                plainFile(collected.get(name), sourceRoot);
                const bytes = readWorkerInput(collected.get(name));
                checkedInputs.set(name, bytes);
                return bytes;
            };
            const reviewed = name => new TextDecoder("utf-8", {fatal: true}).decode(reviewedBytes(name));
            runtimeInputs.web = reviewed("deploy/hostinger/compose.yml");
            runtimeInputs.provenance = JSON.parse(reviewed("deploy/hostinger/selfhost/postgres-upgrade-provenance.json"));
            if (collected.has(PG_PROOF)) {
                runtimeInputs.proof = JSON.parse(reviewed(PG_PROOF));
                // Preserve the reviewed JSON field order across the Rust parser.
                runtimeInputs.inventoryWire = JSON.stringify(runtimeInputs.proof.migrationInventory);
            }
            if (!storageOnly) {
                runtimeInputs.backend = reviewed(COMPOSE_FILE);
                // The verified prefix is immutable. Bind loose files to the
                // exact bytes that enter the archive after the isolated build.
                const rows = [];
                for (const [file, bytes] of history.archived)
                    rows.push({path: "supabase/migrations/" + file, sha256: hash(bytes)});
                for (const file of history.loose) {
                    const path = "supabase/migrations/" + file;
                    rows.push({path, sha256: hash(reviewedBytes(path))});
                }
                runtimeInputs.migrations = rows;
            } else {
                runtimeInputs.gateway = new TextDecoder("utf-8", {fatal: true}).decode(
                    checkedInputs.get("deploy/hostinger/Caddyfile"),
                );
                const dbRoot = "deploy/hostinger/supabase/upstream/volumes/db/";
                // The upstream empty development seed is not mounted on KVM.
                collected.delete(dbRoot + "init/data.sql");
                const catalogue = "deploy/hostinger/backups/database-summary.sql";
                reviewed(catalogue);
                runtimeInputs.catalogueSha256 = hash(checkedInputs.get(catalogue));
                runtimeInputs.bootstrap = Object.create(null);
                for (const name of collected.keys()) {
                    if (!name.startsWith(dbRoot)) continue;
                    reviewed(name);
                    runtimeInputs.bootstrap[name.slice(dbRoot.length)] = hash(checkedInputs.get(name));
                }
                if (!noEdge) {
                    runtimeInputs.backend = reviewed(COMPOSE_FILE);
                    runtimeInputs.controller = reviewed("deploy/hostinger/updates/updater.py");
                    runtimeInputs.deliveryOnly = deliveryOnly;
                    runtimeInputs.paths = [...collected.keys(), ...generated.keys()].filter(path => !path.startsWith("site/"));
                } else {
                    // A rendered replacement will be staged under this name.
                    runtimeInputs.fragments.push(reviewed(COMPOSE_FILE));
                    checkedInputs.delete(COMPOSE_FILE);
                    collected.delete(COMPOSE_FILE);
                    if (nativeCompose) {
                        collected.delete("deploy/hostinger/finance/native-compose.yml");
                        // Replaced below with the exact bytes compiled into the verifier.
                        collected.delete("deploy/hostinger/selfhost/compose.native.yml");
                        collected.delete("deploy/hostinger/finance/native-mail-admin.yml");
                    }
                    runtimeInputs.paths = [...collected.keys()].filter(name => !name.startsWith("site/"));
                }
            }
            const built = rustArtifacts(sourceRoot, commit, deliveryOnly, noEdge, nativeCompose, runtimeInputs);
            nativeRuntime = built.runtime;
            for (const path of built.omit) {
                if (!storageOnly || noEdge || !path.startsWith("supabase/functions/") || !collected.delete(path))
                    throw new Error("Unexpected native retirement path.");
            }
            for (const [path, data] of built.artifacts) {
                if (generated.has(path) || collected.has(path)) throw new Error("Duplicate release path.");
                generated.set(path, data);
            }
        }
        // Keep the installed updater's exact paths, digests and approval rules.
        for (const [file, bytes] of incremental ? [] : history.archived) {
            const path = "supabase/migrations/" + file;
            if (generated.has(path) || collected.has(path)) throw new Error("Duplicate release path.");
            generated.set(path, bytes);
        }
        for (const [name, path] of [
            ...collected,
            ...[...generated.keys()].map((name) => [name, null]),
        ].sort(([a], [b]) => a.localeCompare(b))) {
            safePath(name);
            const info =
                path === null
                    ? {size: generated.get(name).length, mode: 0o644}
                    : plainFile(path, sourceRoot);
            if (
                tracked &&
                path !== null &&
                !name.startsWith("site/") &&
                !tracked.has(relative(sourceRoot, path).split(sep).join("/"))
            ) {
                throw new Error(
                    "Runtime input is not tracked by the release source commit.",
                );
            }
            const data = path === null ? generated.get(name) : readFileSync(path);
            if (checkedInputs.has(name) && !checkedInputs.get(name).equals(data))
                throw new Error("Checked runtime input changed during release assembly.");
            total += data.length;
            if (total > MAX_TOTAL_BYTES || data.length !== info.size)
                throw new Error("Release input changed or exceeded its size bound.");
            assertNoCredentials(data, name, publicKey, forbiddenValues);
            if (
                name.startsWith("site/") &&
                name.endsWith(".js") &&
                data.includes(Buffer.from(API_URL)) &&
                data.includes(Buffer.from(publicKey))
            )
                configuredBundle = true;
            const destination = join(stage, name);
            mkdirSync(dirname(destination), {recursive: true, mode: 0o755});
            writeFileSync(destination, data, {
                flag: "wx",
                mode: info.mode & 0o111 ? 0o755 : 0o644,
            });
            files.push({path: name, sha256: hash(data), size: data.length});
        }
        if (
            !files.some((file) => file.path === "site/index.html") ||
            !configuredBundle
        )
            throw new Error(
                "Frontend build is missing its CMS public configuration.",
            );
        verifyCheckout();
        const migrations = files
            .filter((file) => file.path.startsWith("supabase/migrations/"))
            .map((file) => {
                const match = /^supabase\/migrations\/(\d{14})_([a-z0-9_]+)\.sql$/.exec(
                    file.path,
                );
                if (!match) throw new Error("Unexpected migration path.");
                return {version: match[1], path: file.path, sha256: file.sha256};
            })
            .sort((a, b) => a.version.localeCompare(b.version));
        if (
            (!migrations.length && !incremental) ||
            new Set(migrations.map((item) => item.version)).size !== migrations.length
        )
            throw new Error("Invalid migration inventory.");
        // Verify proof inventories against the exact staged bytes entering the tar.
        if (storageOnly && migrations.length)
            throw new Error("Unexpected migrations in a storage-only package.");
        if (storageOnly && (!nativeRuntime || !history.installed))
            throw new Error("Native runtime requires the verified installed baseline.");
        if (rust && !nativeRuntime)
            throw new Error("Missing Rust runtime decision.");
        if (rust && !storageOnly) {
            const staged = [...prefix, ...migrations].map(({path, sha256}) => ({path, sha256}));
            if (JSON.stringify(staged) !== JSON.stringify(runtimeInputs.migrations))
                throw new Error("Migration inventory changed during native release assembly.");
        }
        const runtime = rust ? nativeRuntime :
            legacyRuntimeMetadata(stage, [...prefix, ...migrations], history.installed !== undefined);
        const list = join(stage, "release-files.list");
        writeFileSync(list, files.map((file) => file.path).join("\0") + "\0", {
            mode: 0o600,
        });
        archiveDescriptor = openSync(
            stagedArchive,
            constants.O_RDWR |
            constants.O_CREAT |
            constants.O_EXCL |
            constants.O_NOFOLLOW,
            0o600,
        );
        fchmodSync(archiveDescriptor, 0o600);
        execFileSync(
            "tar",
            [
                "--format=ustar",
                "--sort=name",
                "--mtime=@0",
                "--owner=0",
                "--group=0",
                "--numeric-owner",
                "-czf",
                "-",
                "--null",
                "--verbatim-files-from",
                "--files-from",
                list,
            ],
            {
                cwd: stage,
                stdio: ["ignore", archiveDescriptor, "pipe"],
            },
        );
        fsyncSync(archiveDescriptor);
        if (rust && fstatSync(archiveDescriptor).size > 64 * 1024 * 1024)
            throw new Error("Native CMS release exceeds the KVM1 archive limit.");
        const manifest = {
            schemaVersion: 1,
            repository: REPOSITORY,
            branch: "main",
            commit,
            archiveSha256: archiveDigest(archiveDescriptor),
            siteEntry: "site/index.html",
            publicBuild: {apiUrl: API_URL, publishableKeySha256: hash(publicKey)},
            files,
            migrations,
            ...(incremental ? {installedMigrationPrefix} : {}),
            runtime,
        };
        closeSync(archiveDescriptor);
        archiveDescriptor = undefined;
        writeFileSync(stagedManifest, JSON.stringify(manifest, null, 2) + "\n", {
            flag: "wx",
            mode: 0o600,
        });
        try {
            linkSync(stagedArchive, join(target, "cms-release.tar.gz"));
            linkSync(stagedManifest, join(target, "cms-release.json"));
            fsyncSync(outputDescriptor);
        } catch {
            // Two fixed names cannot be published as an atomic pair. A late collision
            // or I/O failure may leave an unpaired archive: fail and require operator
            // inspection. Unlinking a final name could destroy another writer's leaf.
            throw new Error(
                "Release publication failed; refusing to overwrite existing artifacts. Inspect the output before retrying.",
            );
        }
        return {archivePath, manifestPath, manifest};
    } finally {
        try {
            if (archiveDescriptor !== undefined) closeSync(archiveDescriptor);
        } finally {
            try {
                if (stageEntry !== undefined)
                    rmSync(stageEntry, {recursive: true, force: true});
            } finally {
                try {
                    if (stageDescriptor !== undefined) closeSync(stageDescriptor);
                } finally {
                    closeSync(outputDescriptor);
                }
            }
        }
    }
}

if (
    process.argv[1] &&
    resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
    try {
        const args = process.argv.slice(2);
        const flags = {};
        if (args.length % 2) throw new Error("Arguments require explicit values.");
        for (let index = 0; index < args.length; index += 2) {
            if (
                !["--commit", "--output", "--source-root"].includes(args[index]) ||
                flags[args[index]]
            )
                throw new Error("Unknown or repeated release argument.");
            flags[args[index]] = args[index + 1];
        }
        if (!flags["--output"])
            throw new Error("A release output directory is required.");
        const excluded = [
            "SUPABASE_SERVICE_ROLE_KEY",
            "SUPABASE_SECRET_KEY",
            "POSTGRES_PASSWORD",
            "JWT_SECRET",
            "SMTP_PASS",
            "PORTAL_NOTIFICATION_SMTP_PASSWORD",
            "PORTAL_NOTIFICATION_SERVICE_KEY",
            "PORTAL_PUSH_SERVICE_KEY",
            "PORTAL_PUSH_VAPID_PRIVATE_KEY",
        ]
            .map((key) => process.env[key])
            .filter(Boolean);
        createRelease({
            installedBaseline: process.env.PORTAL_KVM_BASELINE || undefined,
            commit: flags["--commit"],
            sourceRoot: flags["--source-root"] ?? ".",
            outputDirectory: flags["--output"],
            publicConfig: {
                apiUrl: process.env.VITE_SUPABASE_URL,
                publishableKey: process.env.VITE_SUPABASE_PUBLISHABLE_KEY,
            },
            forbiddenValues: excluded,
        });
        console.log(
            "Created immutable CMS release archive and hash manifest; no credential values printed.",
        );
    } catch {
        console.error(
            "CMS release packaging failed; verify source, public build configuration and reviewed runtime provenance. Inspect output artifacts before retrying: failed publication may leave an unpaired artifact.",
        );
        process.exitCode = 1;
    }
}
