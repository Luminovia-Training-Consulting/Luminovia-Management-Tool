/**
 * Native recovery drill using a synthetic complete backup. Real age/PostgreSQL/file operations exercise recovery; normal instances and real accounts are not fixtures.
 */
import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import {lstat, mkdir, mkdtemp, readFile, rm, writeFile} from "node:fs/promises";
import {dirname, resolve} from "node:path";
import {fileURLToPath} from "node:url";
import {candidateDatabaseImage, createIsolatedDatabase} from "../restore-check.mjs";
import {collectCommand} from "../backup.mjs";
import {backupAgeSeconds, restoreComplete} from "./restore_complete.mjs";
import {installExtensionRecovery} from "./extension_recovery.mjs";
import {migrationPlanner} from "../../../scripts/migration-history.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const age = process.env.AGE_TEST_BINARY ?? "age";
const keygen = process.env.AGE_KEYGEN_TEST_BINARY ?? "age-keygen";
const privateRoot = resolve(here, "../../../.local/hostinger");
const previousUmask = process.umask(0o077);
assert.equal(backupAgeSeconds("2026-11-26T11:00:00.000Z", Date.parse("2026-11-26T12:00:00.000Z")), 3600);
assert.equal(backupAgeSeconds(undefined, Date.parse("2026-11-26T12:00:00.000Z")), null);
assert.equal(backupAgeSeconds("2026-11-26T13:00:00.000Z", Date.parse("2026-11-26T12:00:00.000Z")), null);
await mkdir(privateRoot, {recursive: true, mode: 0o700});
const temporary = await mkdtemp(resolve(privateRoot, "complete-fixture-"));
let source;
try {
    await collectCommand("docker", ["image", "inspect", candidateDatabaseImage])
        .catch(() => collectCommand("docker", ["pull", candidateDatabaseImage]));
    const identity = resolve(temporary, "fictional.agekey");
    await collectCommand(keygen, ["-o", identity]);
    const recipient = await collectCommand(keygen, ["-y", identity]);
    const recipientFile = resolve(temporary, "recipient.txt");
    await writeFile(recipientFile, recipient + "\n", {mode: 0o600});
    source = await createIsolatedDatabase(candidateDatabaseImage);
    await source.sql("create role postgres; create role service_role;");
    const recovery = JSON.parse(
        await readFile(resolve(here, "extension-recovery.json"), "utf8"),
    );
    await installExtensionRecovery(
        source,
        recovery.versions,
        recovery,
        temporary,
    );
    await source.sql(
        "create schema extensions; create extension pgcrypto with schema extensions; create extension btree_gist with schema extensions; create extension pg_net; create extension supabase_vault; alter function net.http_get(text,jsonb,jsonb,integer) set search_path=net; alter function vault.create_secret(text,text,text,uuid) set search_path='';",
    );
    await source.sql(
        "create role fictional_reader; create role fictional_login login password 'Fictional-only-never-a-user-password!'; grant fictional_reader to fictional_login with inherit false, set true, admin false; create table public.fixture(id integer primary key, body text not null); alter table public.fixture enable row level security; create policy fixture_scope on public.fixture for select using(current_user='fictional_login'); insert into public.fixture values(1,'Fictional complete encrypted recovery'); grant select on public.fixture to fictional_reader; create database _supabase;",
    );
    const fixtureQuery = await collectCommand(migrationPlanner(), ["restore-fixture-query"], {environment: {}});
    const fixtureProof = await source.sql(fixtureQuery);
    assert.equal(await collectCommand(migrationPlanner(), ["verify-restore-fixture"], {
        environment: {}, input: fixtureProof,
    }), "verified");
    await collectCommand(
        "docker",
        [
            "exec",
            "-i",
            source.name,
            "psql",
            "-U",
            source.operator,
            "-d",
            "_supabase",
            "-X",
            "-qAt",
            "-v",
            "ON_ERROR_STOP=1",
        ],
        {
            input:
                "create table public.fixture_metadata(id integer primary key);insert into public.fixture_metadata values(9); grant connect on database _supabase to fictional_reader; alter database _supabase set statement_timeout='3s'; alter role fictional_login in database _supabase set search_path='public'; comment on database _supabase is 'Fictional metadata recovery';",
        },
    );
    const generated = JSON.parse(
        await collectCommand("python3", [
            resolve(here, "make_fixture.py"),
            "--container",
            source.name,
            "--directory",
            resolve(temporary, "generated"),
            "--age",
            age,
            "--recipient-file",
            recipientFile,
        ]),
    );
    assert.equal(generated.status, "complete");
    const sourceManifest = await readFile(resolve(generated.backup, "manifest.json"));
    const sourceManifestSha256 = createHash("sha256").update(sourceManifest).digest("hex");
    const replicas = resolve(temporary, "independent-reader", "replicas");
    const pin = resolve(temporary, "authorised-source-pin.json");
    const config = resolve(temporary, "reader.json");
    const reader = resolve(here, "recovery_reader.py");
    await mkdir(replicas, {recursive: true, mode: 0o700});
    const receipt = await collectCommand("python3", [reader, "pin", "--backup", generated.backup]);
    await writeFile(pin, receipt, {mode: 0o600});
    await writeFile(config, JSON.stringify({
        source: dirname(generated.backup),
        replicas,
        pin,
        identity,
        ...(age !== "age" && {age: resolve(age)}),
        maxAgeHours: 48,
    }), {mode: 0o600});
    const replicated = JSON.parse(await collectCommand("python3", [reader, "replicate", "--config", config]));
    assert.equal(replicated.manifestSha256, sourceManifestSha256);
    const replica = resolve(replicas, replicated.backup);
    const replicaEvidence = JSON.parse(
        await collectCommand("python3", [
            resolve(here, "complete_backup.py"),
            "--verify-replica",
            replica,
            "--manifest-sha256",
            sourceManifestSha256,
            "--max-age-hours",
            "48",
        ]),
    );
    assert.equal(replicaEvidence.status, "replica_ciphertext_verified");
    assert.equal(replicaEvidence.manifestSha256, sourceManifestSha256);
    assert.equal(replicaEvidence.decryptionPerformed, false);
    const wrongIdentity = resolve(temporary, "wrong-fictional.agekey");
    await collectCommand(keygen, ["-o", wrongIdentity]);
    const report = resolve(generated.backup, "desktop-restore-result.json");
    await assert.rejects(
        restoreComplete({
            backup: generated.backup,
            identity: wrongIdentity,
            age,
        }),
    );
    await assert.rejects(readFile(report), {code: "ENOENT"});
    const result = await restoreComplete({
        backup: generated.backup,
        identity,
        age,
        inspectRestored: async ({database, baseline}) => {
            assert.equal(baseline.status, "passed");
            assert.equal(
                await database.sql("select count(*) from public.fixture;"),
                "1",
            );
        },
    });
    assert.equal(result.databases, 3);
    assert.equal(
        result.sourceRolePasswordsAttributesMembershipsAndGrantorsExact,
        true,
    );
    assert.equal(
        result.allDatabaseCountsRlsPoliciesAndFunctionPermissionsExact,
        true,
    );
    assert.equal(result.privateFileBytesAndSecretConfigurationHashesExact, true);
    assert.equal(result.extensionRecoveryEmbedded, true);
    assert.equal(result.backupAgeEvidence, "encrypted-catalog-startedAt");
    assert.equal(Number.isInteger(result.backupAgeAtNativeVerificationSeconds), true);
    assert.equal(result.nativeVerificationDurationMs > 0, true);
    assert.equal(typeof result.nativeVerificationStartedAt, "string");
    assert.equal(typeof result.nativeVerificationCompletedAt, "string");
    const reportStat = await lstat(report);
    assert.equal(reportStat.mode & 0o777, 0o600);
    assert.deepEqual(JSON.parse(await readFile(report, "utf8")), result);
    const previousEvidence = await readFile(report);
    await assert.rejects(
        restoreComplete({
            backup: generated.backup,
            identity: wrongIdentity,
            age,
        }),
    );
    assert.deepEqual(await readFile(report), previousEvidence);
    const replacement = await restoreComplete({
        backup: generated.backup,
        identity,
        age,
    });
    const replacementEvidence = await readFile(report);
    assert.notDeepEqual(replacementEvidence, previousEvidence);
    assert.deepEqual(JSON.parse(replacementEvidence), replacement);
    const replacementStat = await lstat(report);
    assert.equal(replacementStat.mode & 0o777, 0o600);
    await rm(pin);
    const drilled = JSON.parse(await collectCommand("python3", [reader, "drill", "--config", config]));
    assert.equal(drilled.status, "isolated_restore_verified");
    assert.equal(drilled.manifestSha256, sourceManifestSha256);
    const drillReport = resolve(replicas, "verified-restore.json");
    const receiptAfterDrill = JSON.parse(await readFile(drillReport, "utf8"));
    assert.equal(receiptAfterDrill.native.databases, 3);
    assert.equal(receiptAfterDrill.native.privateFileBytesAndSecretConfigurationHashesExact, true);
    assert.equal((await lstat(drillReport)).mode & 0o777, 0o600);
    assert.deepEqual(await readFile(resolve(replica, "manifest.json")), sourceManifest);
    await assert.rejects(readFile(resolve(replica, "desktop-restore-result.json")), {code: "ENOENT"});
    console.log(
        `- **Native complete encrypted recovery passed** — ${replacement.databases} PostgreSQL databases; ${replacement.files} files; native verification ${replacement.nativeVerificationDurationMs} ms; conservative backup age ${replacement.backupAgeAtNativeVerificationSeconds} s. Fictional data, isolated networkless resources; live-service RTO not measured.`,
    );
} finally {
    process.umask(previousUmask);
    if (source) await source.cleanup();
    await rm(temporary, {recursive: true, force: true});
}
