/**
 * Restore reviewed extension versions, ACLs and function settings after logical recovery. Version/hash checks reject a different extension inventory as equivalent.
 */
import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import {chmod, mkdir, writeFile} from "node:fs/promises";
import {resolve} from "node:path";
import {collectCommand} from "../backup.mjs";

// Public original installer bytes only. Never called against a live container.
// Install only the captured, verified extension catalog and check the available version.
export async function installExtensionRecovery(
    database,
    requested,
    recovery,
    temporary,
) {
    assert.equal(recovery.format, "luminovia-extension-recovery-v1");
    assert.equal(
        recovery.bootstrapImage,
        "supabase/postgres:17.6.1.136@sha256:f371b5f3f2ac0a05703f33d6e6134515fb2498cab708fb948a0aeb7481467c00",
    );
    assert.match(database.name, /^portal-restore-[0-9a-f-]{36}$/);
    const labels = JSON.parse(
        await collectCommand("docker", [
            "inspect",
            "--format",
            "{{json .Config.Labels}}",
            database.name,
        ]),
    );
    assert.equal(
        labels["org.luminovia.portal.restore-validation"],
        database.name.slice("portal-restore-".length),
    );
    const host = JSON.parse(
        await collectCommand("docker", [
            "inspect",
            "--format",
            "{{json .HostConfig}}",
            database.name,
        ]),
    );
    assert.equal(host.NetworkMode, "none");
    assert(!host.PortBindings || !Object.keys(host.PortBindings).length);
    const selected = Object.keys(requested).filter(
        (name) => requested[name] === recovery.versions[name],
    );
    const directory = resolve(temporary, "legacy-extension-installers");
    await mkdir(directory, {recursive: true, mode: 0o700});
    // Docker copies the modes into the extension directory. The public
    // installers must remain readable to the PostgreSQL process even under
    // a backup operator's restrictive umask. The parent stays private.
    await chmod(directory, 0o755);
    let count = 0;
    for (const [name, file] of Object.entries(recovery.files)) {
        assert.match(name, /^[a-z0-9_-]+(?:--[a-zA-Z0-9_.-]+)?\.(?:control|sql)$/);
        if (
            !selected.some(
                (ext) => name === ext + ".control" || name.startsWith(ext + "--"),
            )
        )
            continue;
        const contents = Buffer.from(file.base64, "base64");
        assert(contents.length < 1024 * 1024);
        assert.equal(contents.length, file.bytes);
        assert.equal(
            createHash("sha256").update(contents).digest("hex"),
            file.sha256,
        );
        const destination = resolve(directory, name);
        await writeFile(destination, contents, {mode: 0o600});
        await chmod(destination, 0o644);
        count++;
    }
    if (count) {
        const share = await collectCommand("docker", [
            "exec",
            database.name,
            "pg_config",
            "--sharedir",
        ]);
        assert.match(share, /^\/(?:usr|nix)\/[A-Za-z0-9_./-]+$/);
        await collectCommand("docker", [
            "cp",
            directory + "/.",
            database.name + ":" + share + "/extension",
        ]);
    }
    return {
        extensions: selected,
        installerFiles: count,
        bootstrapImage: recovery.bootstrapImage,
    };
}

// Normalize known restore-related ACL representation against the expected inventory; do not silently accept unexpected privileges.
export async function canonicalizePrivileges(_database, actual, expected) {
    const descriptors = [];
    const ids = new Map();
    const register = (item, kind) => {
        const value = {acl: item.acl, owner: item.owner, kind};
        const key = JSON.stringify(value);
        if (!ids.has(key)) {
            ids.set(key, descriptors.length);
            descriptors.push(value);
        }
        return ids.get(key);
    };
    for (const summary of [actual, expected])
        for (const [field, kind] of [
            ["tables", "r"],
            ["functions", "f"],
        ])
            for (const item of summary[field]) register(item, kind);
    if (descriptors.length === 0) return;
    const {migrationPlanner} = await import("../../../scripts/migration-history.mjs");
    const canonical = JSON.parse(await collectCommand(
        migrationPlanner(), ["restore-acl"],
        {environment: {}, input: JSON.stringify(descriptors)},
    ));
    assert(Array.isArray(canonical) && canonical.length === descriptors.length &&
        canonical.every(id => Number.isSafeInteger(id) && id >= 0 && id < descriptors.length));
    for (const summary of [actual, expected])
        for (const [field, kind] of [
            ["tables", "r"],
            ["functions", "f"],
        ])
            for (const item of summary[field]) {
                const id = register(item, kind);
                item.acl = canonical[id];
            }
}

// pg_dump deliberately omits member definitions of an extension, including
// later ALTER FUNCTION settings. Replay the captured settings only for genuine
// extension members; ordinary application functions must survive pg_restore
// unchanged and are checked without this repair.
// Replay captured settings only for the expected extension functions.
export async function restoreExtensionFunctionSettings(
    database,
    source,
    dbname,
) {
    const {migrationPlanner} = await import("../../../scripts/migration-history.mjs");
    const planner = migrationPlanner();
    const psql = [
        "exec", "-i", database.name, "psql", "-U", "supabase_admin",
        "-d", dbname, "-X", "-qAt", "-v", "ON_ERROR_STOP=1",
    ];
    const query = await collectCommand(planner, ["extension-targets"], {environment: {}});
    const rows = await collectCommand("docker", psql, {input: query});
    const targets = rows ? rows.split("\n").map(row => JSON.parse(row)) : [];
    const settings = source.functions.map(
        ({schema, name, arguments: args, configuration}) => ({schema, name, args, configuration}),
    );
    const sql = await collectCommand(planner, ["extension-plan"], {
        environment: {},
        input: JSON.stringify({source: settings, targets}),
    });
    await collectCommand("docker", psql, {input: sql});
}
