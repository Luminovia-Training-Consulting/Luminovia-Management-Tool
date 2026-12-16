/**
 * Decrypt and verify a complete recovery set in private scratch paths. Restore databases/files into isolated resources and clean up only resources owned by this drill.
 */
import assert from "node:assert/strict";
import {execFile} from "node:child_process";
import {createHash, randomUUID} from "node:crypto";
import {constants} from "node:fs";
import {lstat, mkdir, open, readFile, rename, rm} from "node:fs/promises";
import {dirname, resolve} from "node:path";
import {performance} from "node:perf_hooks";
import {fileURLToPath, pathToFileURL} from "node:url";
import {isDeepStrictEqual, promisify} from "node:util";
import {createIsolatedDatabase} from "../restore-check.mjs";
import {collectCommand} from "../backup.mjs";
import {canonicalizePrivileges, installExtensionRecovery, restoreExtensionFunctionSettings,} from "./extension_recovery.mjs";
import {verifyRecoveredCredentials} from "./credential_recovery.mjs";
import {verifyRestoredRecoveryInventory} from "./postgres_recovery_witness.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const summaryDigest = "88bb1d6cbd246c476ba1ad0406a9fe6d9636a4cdf98b5047c81cb497674fc099";
const summaryLimit = 1024 * 1024;

// In a source checkout, build only from the tool beside this module. Neither
// the caller's working directory nor any recovery payload selects the project.
async function databaseSummary() {
    let file;
    let bytes;
    try {
        file = await open(resolve(here, "database-summary.sql"),
            constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
    } catch (error) {
        if (error.code !== "ENOENT") throw error;
        const checkout = resolve(here, "../../..");
        const manifest = "scripts/revamp/migration-history/Cargo.toml";
        assert((await lstat(resolve(checkout, manifest))).isFile(), "Missing local summary generator");
        const env = {CARGO_PROFILE_DEV_DEBUG: "0", CARGO_INCREMENTAL: "0"};
        for (const key of ["PATH", "HOME", "CARGO_HOME", "RUSTUP_HOME", "TMPDIR"])
            if (process.env[key]) env[key] = process.env[key];
        const {stdout} = await promisify(execFile)("cargo", [
            "run", "--quiet", "--locked", "--manifest-path", manifest, "--", "database-summary",
        ], {cwd: checkout, env, timeout: 300000, encoding: "buffer", maxBuffer: summaryLimit});
        bytes = stdout;
    }
    if (file) {
        try {
            const info = await file.stat();
            assert(info.isFile() && info.size <= summaryLimit, "Unsafe database summary");
            bytes = await file.readFile();
        } finally {
            await file.close();
        }
    }
    assert.equal(createHash("sha256").update(bytes).digest("hex"), summaryDigest,
        "Database summary does not match the reviewed release");
    return bytes.toString("utf8");
}

// Quote a SQL identifier, including embedded quotation marks.
const identifier = (s) => '"' + s.replaceAll('"', '""') + '"';
// Quote a SQL text value only; object identifiers need a separate quoting path.
const literal = (s) => "'" + s.replaceAll("'", "''") + "'";
// Normalize only explicitly known operator-dependent text fields for reproducible restore comparison.
const normalize = (text, operator) =>
    text
        .split("\n")
        .map((s) => s.trim())
        .filter(
            (s) =>
                s &&
                !s.startsWith("--") &&
                !s.startsWith("\\") &&
                s !== "CREATE ROLE " + operator + ";" &&
                !s.startsWith("ALTER ROLE " + operator + " "),
        )
        .sort();

// Return a conservative age from the encrypted catalog's earliest capture time; legacy or future-dated timestamps are not age evidence.
export function backupAgeSeconds(startedAt, measuredAt = Date.now()) {
    if (typeof startedAt !== "string" || !Number.isFinite(measuredAt)) return null;
    const started = Date.parse(startedAt);
    if (!Number.isFinite(started) || started > measuredAt) return null;
    return Math.floor((measuredAt - started) / 1000);
}

// Replace only a private, caller-owned report after every byte has been durably written.
async function writePrivateJsonAtomic(path, value) {
    const parent = dirname(path);
    const directory = await lstat(parent);
    assert(directory.isDirectory() && !directory.isSymbolicLink());
    assert.equal(directory.uid, process.getuid());
    assert.equal(directory.mode & 0o077, 0);

    try {
        const existing = await lstat(path);
        assert(existing.isFile() && !existing.isSymbolicLink());
        assert.equal(existing.uid, process.getuid());
        assert.equal(existing.mode & 0o077, 0);
    } catch (error) {
        if (error.code !== "ENOENT") throw error;
    }

    const temporary = path + "." + randomUUID() + ".tmp";
    let file;
    try {
        file = await open(
            temporary,
            constants.O_WRONLY | constants.O_CREAT | constants.O_EXCL | constants.O_NOFOLLOW,
            0o600,
        );
        await file.writeFile(JSON.stringify(value, null, 2) + "\n", "utf8");
        await file.sync();
        await file.close();
        file = undefined;
        await rename(temporary, path);
        const parentHandle = await open(parent, constants.O_RDONLY | constants.O_DIRECTORY);
        try {
            await parentHandle.sync();
        } finally {
            await parentHandle.close();
        }
    } finally {
        if (file) await file.close();
        await rm(temporary, {force: true});
    }
}

// Decrypt into owned private scratch storage, restore databases/extensions/roles, and verify bytes and credentials before cleanup.
export async function restoreComplete({
                                          backup,
                                          identity,
                                          age = "age",
                                          report = resolve(backup, "desktop-restore-result.json"),
                                          image,
                                          manifestSha256,
                                          credentialLedger,
                                          inspectRestored,
                                      }) {
    const nativeVerificationStartedAt = new Date().toISOString();
    const nativeVerificationStart = performance.now();
    const summarySQL = await databaseSummary();
    const privateRoot = resolve(here, "../../../.local/hostinger");
    await mkdir(privateRoot, {recursive: true, mode: 0o700});
    const temporary = resolve(privateRoot, "complete-restore-" + randomUUID());
    const diagnostic = resolve(
        privateRoot,
        "complete-restore-" + randomUUID() + ".stderr",
    );
    let database;
    let passed = false;
    try {
        await collectCommand("python3", [
            resolve(here, "unpack_complete.py"),
            "--backup",
            resolve(backup),
            "--identity",
            resolve(identity),
            "--output",
            temporary,
            "--age",
            age,
            ...(manifestSha256 === undefined ? [] : ["--manifest-sha256", manifestSha256]),
        ]);
        const catalog = JSON.parse(
            await readFile(resolve(temporary, "catalog.json"), "utf8"),
        );
        const expectedImage = image ?? catalog.image;
        assert.equal(
            expectedImage,
            catalog.image,
            "Complete recovery must first prove the original immutable image. Candidate testing is a separate reviewed procedure.",
        );
        database = await createIsolatedDatabase(expectedImage, {
            recoveryEvidence: catalog,
        });
        const recovery =
            catalog.extensionRecovery ??
            JSON.parse(
                await readFile(resolve(here, "extension-recovery.json"), "utf8"),
            );
        const sourceVersions = Object.assign(
            {},
            ...catalog.databases.map((d) => d.summary.extensions),
        );
        const extensionRecovery = await installExtensionRecovery(
            database,
            sourceVersions,
            recovery,
            temporary,
        );
        const globals = await readFile(resolve(temporary, "globals.sql"), "utf8");
        assert(
            globals.length < 8 * 1024 * 1024,
            "Unexpectedly large source globals.",
        );
        await database.sql(
            globals.replace(/^CREATE ROLE supabase_admin;\r?$/m, ""),
            diagnostic,
        );
        for (const source of catalog.databases) {
            assert(
                typeof source.name === "string" &&
                source.name.length > 0 &&
                source.name.length <= 63,
            );
            assert.match(source.part, /^database-\d{3}\.dump\.age$/);
            const exists = await database.sql(
                "select exists(select 1 from pg_database where datname=" +
                literal(source.name) +
                ")::text;",
            );
            if (exists !== "true") {
                assert.equal(source.encoding, "UTF8");
                const locale =
                    source.localeProvider === "i"
                        ? "locale_provider icu icu_locale " + literal(source.locale)
                        : "locale_provider libc lc_collate " +
                        literal(source.collate) +
                        " lc_ctype " +
                        literal(source.ctype);
                await database.sql(
                    "create database " +
                    identifier(source.name) +
                    " template template0 encoding 'UTF8' " +
                    locale +
                    " owner " +
                    identifier(source.owner) +
                    ";",
                );
            }
            await database.sql(
                "alter database " +
                identifier(source.name) +
                " owner to " +
                identifier(source.owner) +
                "; alter database " +
                identifier(source.name) +
                " connection limit " +
                Number(source.summary.database_settings.connection_limit) +
                ";",
            );
            const archive = "/tmp/complete-recovery.dump";
            await collectCommand("docker", [
                "cp",
                resolve(temporary, source.part.replace(/\.age$/, "")),
                database.name + ":" + archive,
            ]);
            // Keep the database itself: preloaded cron/net workers may be connected to
            // postgres. Restore schema/data transactionally and replay the captured DB
            // metadata separately, solely inside this labelled networkless cluster.
            await collectCommand(
                "docker",
                [
                    "exec",
                    database.name,
                    "pg_restore",
                    "-U",
                    database.operator,
                    "--role",
                    "supabase_admin",
                    "--dbname",
                    source.name,
                    "--clean",
                    "--if-exists",
                    "--single-transaction",
                    "--exit-on-error",
                    archive,
                ],
                {errorFile: diagnostic},
            );
            const settings = source.summary.database_settings;
            await database.sql(
                "update pg_database set datacl=" +
                (settings.acl === null
                    ? "NULL"
                    : literal(settings.acl) + "::aclitem[]") +
                ",datistemplate=" +
                (settings.template ? "true" : "false") +
                " where datname=" +
                literal(source.name) +
                "; comment on database " +
                identifier(source.name) +
                " is " +
                (settings.comment === null ? "NULL" : literal(settings.comment)) +
                ";",
            );
            // aclitem input resolves the restored role names; source grantors/options
            // are preserved exactly instead of replacing them with broad test grants.
            await database.sql(
                "alter database " + identifier(source.name) + " reset all;",
            );
            for (const entry of settings.settings) {
                const prefix =
                    entry.role === null
                        ? "alter database " + identifier(source.name)
                        : "alter role " +
                        identifier(entry.role) +
                        " in database " +
                        identifier(source.name);
                await database.sql(prefix + " reset all;");
                for (const value of entry.values) {
                    const equals = value.indexOf("=");
                    assert(equals > 0);
                    const key = value.slice(0, equals);
                    assert.match(key, /^[A-Za-z_][A-Za-z0-9_.]*$/);
                    await database.sql(
                        prefix +
                        " set " +
                        key.split(".").map(identifier).join(".") +
                        " to " +
                        literal(value.slice(equals + 1)) +
                        ";",
                    );
                }
            }
            await restoreExtensionFunctionSettings(
                database,
                source.summary,
                source.name,
            );
            const restored = JSON.parse(
                await collectCommand(
                    "docker",
                    [
                        "exec",
                        "-i",
                        database.name,
                        "psql",
                        "-U",
                        "supabase_admin",
                        "-d",
                        source.name,
                        "-X",
                        "-qAt",
                        "-v",
                        "ON_ERROR_STOP=1",
                    ],
                    {input: summarySQL},
                ),
            );
            const expectedSummary = structuredClone(source.summary);
            await canonicalizePrivileges(database, restored, expectedSummary);
            assert(
                isDeepStrictEqual(restored, expectedSummary),
                "Restored all-database table counts/RLS/policies/function permissions/database settings/extensions differ.",
            );
        }
        const actualGlobals = await collectCommand("docker", [
            "exec",
            database.name,
            "pg_dumpall",
            "-U",
            database.operator,
            "--globals-only",
        ]);
        // Never attach raw SQL or role password hashes to a failed assertion.
        assert(
            isDeepStrictEqual(
                normalize(actualGlobals, database.operator),
                normalize(globals),
            ),
            "Restored password-bearing role attributes/memberships/grantors/options differ.",
        );
        const reviewedImageWitnessBoundToRestoredMigrationSources =
            await verifyRestoredRecoveryInventory(database, catalog);
        const files = JSON.parse(
            await readFile(
                resolve(temporary, "filesystem-verification.json"),
                "utf8",
            ),
        );
        assert.equal(files.status, "passed");
        const credentials = await verifyRecoveredCredentials(
            database,
            temporary,
            catalog,
            credentialLedger,
        );
        const nativeVerificationCompleted = new Date();
        const backupAgeAtNativeVerificationSeconds = backupAgeSeconds(
            catalog.startedAt,
            nativeVerificationCompleted.getTime(),
        );
        const result = {
            status: "passed",
            checkedAt: nativeVerificationCompleted.toISOString(),
            nativeVerificationStartedAt,
            nativeVerificationCompletedAt: nativeVerificationCompleted.toISOString(),
            nativeVerificationDurationMs: Math.round(
                performance.now() - nativeVerificationStart,
            ),
            backupStartedAt:
                backupAgeAtNativeVerificationSeconds === null
                    ? null
                    : catalog.startedAt,
            backupAgeAtNativeVerificationSeconds,
            backupAgeEvidence:
                backupAgeAtNativeVerificationSeconds === null
                    ? "unavailable"
                    : "encrypted-catalog-startedAt",
            image: expectedImage,
            extensionRecovery,
            extensionRecoveryEmbedded: Boolean(catalog.extensionRecovery),
            reviewedImageWitnessBoundToRestoredMigrationSources,
            credentials,
            databases: catalog.databases.length,
            sourceRolePasswordsAttributesMembershipsAndGrantorsExact: true,
            allDatabaseCountsRlsPoliciesAndFunctionPermissionsExact: true,
            privateFileBytesAndSecretConfigurationHashesExact: true,
            archiveModesOwnersGroupsExact: true,
            files: files.regularFiles,
            bytes: files.bytes,
            limitations: [
                "No live VPS data were restored or overwritten.",
                "Database recovery was isolated with no network or host ports; full Auth/HTTP service recovery was not started.",
                "Original filesystem owner/ACL/link metadata were verified against the encrypted inventory; privileged ownership/ACL application and absolute links are intentionally not applied on the desktop.",
                "OS binaries, pinned image layers and reconstructible caches require reinstall/pull/signature refresh from the recorded inventories.",
            ],
        };
        await writePrivateJsonAtomic(resolve(report), result);
        // An imported trusted operator can inspect/rehearse against this already
        // verified native baseline. There is intentionally no CLI arbitrary SQL
        // or apply mode, and the independent baseline result is written first.
        if (inspectRestored) {
            assert.equal(typeof inspectRestored, "function");
            await inspectRestored({database, catalog, temporary, baseline: result});
        }
        passed = true;
        return result;
    } finally {
        try {
            if (database) await database.cleanup();
        } finally {
            await rm(temporary, {recursive: true, force: true});
            if (passed) await rm(diagnostic, {force: true});
        }
    }
}

if (
    process.argv[1] &&
    import.meta.url === pathToFileURL(process.argv[1]).href
) {
    const options = {};
    for (let i = 2; i < process.argv.length; i += 2) {
        const argument = process.argv[i];
        assert(["--backup", "--identity", "--age", "--report", "--manifest-sha256"].includes(argument));
        assert.equal(typeof process.argv[i + 1], "string");
        options[argument === "--manifest-sha256" ? "manifestSha256" : argument.slice(2)] = process.argv[i + 1];
    }
    try {
        assert(options.backup && options.identity);
        const result = await restoreComplete(options);
        console.log(
            "PASS complete encrypted recovery: " +
            result.databases +
            " databases, exact password-bearing roles/permissions and " +
            result.files +
            " restored file/config hashes; owned isolated resources cleaned, secrets withheld.",
        );
    } catch {
        console.error(
            "Complete encrypted recovery did not pass; private diagnostics withheld.",
        );
        process.exitCode = 1;
    }
}
