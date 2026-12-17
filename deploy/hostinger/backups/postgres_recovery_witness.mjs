/** Pass only the recovery evidence to Rust. Never forward container environment
 * variables, credentials, unrelated file contents or unfiltered image metadata. */
import {execFile, spawnSync} from "node:child_process";
import {promisify} from "node:util";
import {pipeline} from "node:stream/promises";
import {collectCommand} from "../backup.mjs";
import {migrationPlanner} from "../../../scripts/migration-history.mjs";

const run = promisify(execFile);
const options = {env: {}, timeout: 30000, maxBuffer: 4096, encoding: "utf8"};

export function validateRecoveryImageWitness(image, catalog) {
    const evidence = catalog?.postgresRecoveryEvidence;
    if (typeof evidence?.proofText !== "string" || Buffer.byteLength(evidence.proofText) > 1024 ** 2)
        throw new Error("Missing or oversized PostgreSQL image proof.");
    // Preserve the wire key order used by the historical inventory hash.
    const wire = JSON.stringify(JSON.parse(evidence.proofText).migrationInventory);
    const databases = catalog.containerConfiguration
        .filter(row => row.Name === "/luminovia-supabase-db-1")
        .map(row => ({
            name: row.Name, id: row.Image, image: row.Config?.Image, running: row.State?.Running,
            project: row.Config?.Labels?.["com.docker.compose.project"],
            service: row.Config?.Labels?.["com.docker.compose.service"],
        }));
    const images = catalog.imageInventory.filter(row => row.Id === databases[0]?.id)
        .map(row => ({id: row.Id, digests: row.RepoDigests}));
    const paths = new Set(evidence.appliedMigrationInventory.map(row => "opt/luminovia-portal/source/" + row.path));
    paths.add(evidence.proofPath);
    const files = catalog.files.filter(file => paths.has(file.path))
        .map(({path, type, sha256, bytes}) => ({path, type, sha256, bytes}));
    const input = JSON.stringify({
        image, catalogImage: catalog.image, format: catalog.format, wire,
        evidence, files, databases, images,
    });
    const result = spawnSync(migrationPlanner(), ["verify-recovery-image"], {...options, input});
    if (result.status !== 0 || result.stdout !== "verified\n")
        throw new Error("PostgreSQL image does not match verified recovery evidence.");
    return image;
}

export async function verifyRestoredRecoveryInventory(database, catalog) {
    const expected = catalog.postgresRecoveryEvidence?.appliedMigrationInventory;
    if (expected === undefined && catalog.postgresRecoveryEvidence == null) return false;
    if (!Array.isArray(expected) || !expected.length || expected.length > 10000)
        throw new Error("Invalid recovery migration inventory.");
    const binary = migrationPlanner();
    const {stdout: input} = await run(binary, ["restore-query", "journal"], options);
    const result = await verifyRows(database, input, "verify-recovery-journal", expected);
    if (result !== String(expected.length) + "\n")
        throw new Error("Restored live migration sources differ from the image witness.");
    return true;
}

// Only forward psql output through a pipe. Application passwords remain in
// the private recovered files opened by Rust, and never enter a command line.
async function verifyRows(database, input, command, metadata) {
    const binary = migrationPlanner();
    const query = database.readOnly(input);
    const report = run(binary, [command], {...options, timeout: 300000});
    try {
        const [{stdout}] = await Promise.all([
            report, query.completed,
            pipeline(query.child.stdout, async function* (rows) {
                yield JSON.stringify(metadata) + "\n";
                yield* rows;
            }, report.child.stdin),
        ]);
        return stdout;
    } catch {
        query.child.kill();
        report.child.kill();
        await Promise.allSettled([query.completed, report]);
        throw new Error(command === "verify-recovery-journal"
            ? "Restored live migration sources differ from the image witness."
            : "Restored credential verification failed.");
    }
}

export async function verifyRecoveredCredentials(database, temporary, catalog, ledgerPath) {
    const server = "opt/luminovia-portal/private/selfhost.env";
    const has = path => catalog.files.some(file => file.path === path);
    if (!has(server)) {
        if (ledgerPath || has(server + ".notification.env"))
            throw new Error("Missing recovered server environment.");
        return {applicable: false, reason: "This disposable fixture has no deployed environment or Auth accounts."};
    }
    const metadata = {temporary, notification: has(server + ".notification.env"), ledger: ledgerPath || null};
    const query = await collectCommand(migrationPlanner(), ["restore-credential-query"], {
        environment: {}, input: JSON.stringify(metadata) + "\n",
    });
    return JSON.parse(await verifyRows(database, query, "verify-restored-credentials", metadata));
}
