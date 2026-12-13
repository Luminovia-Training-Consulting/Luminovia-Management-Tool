/** Bind generated API documentation to the exact ordered SQL migration sources. */
import {createHash} from "node:crypto";
import {lstat, readdir, readFile} from "node:fs/promises";
import {join, resolve} from "node:path";
import {fileURLToPath} from "node:url";
import {migrationSources} from "./migration-history.mjs";

/** Only repository migration directories have a sibling release archive. */
export async function readMigrationFiles(directory, {sqlOnly = false} = {}) {
    const path = resolve(directory instanceof URL ? fileURLToPath(directory) : directory);
    const root = resolve(path, "../..");
    const {archived, loose} = path === join(root, "supabase/migrations")
        ? migrationSources(root)
        : {archived: new Map(), loose: (await readdir(path)).sort()};
    let previous = [...archived.keys()].at(-1)?.slice(0, 14);
    for (const name of loose) {
        if (sqlOnly && !name.endsWith(".sql")) continue;
        const file = join(path, name);
        const version = name.slice(0, 14);
        if (!/^\d{14}_[a-z0-9_]+\.sql$/.test(name) ||
            previous === version || !(await lstat(file)).isFile())
            throw new Error("Unexpected migration file or duplicate version: " + name);
        archived.set(name, await readFile(file));
        previous = version;
    }
    return archived;
}

/** Calculate the public inventory without reading database or customer records. */
export async function readMigrationSourceInventory(directory) {
    const migrations = await readMigrationFiles(directory, {sqlOnly: true});
    const sources = Array.from(migrations, ([name, bytes]) => ({
        version: name.slice(0, 14),
        sha256: createHash("sha256").update(bytes).digest("hex"),
    }));
    return {
        count: sources.length,
        latestVersion: sources.at(-1)?.version,
        fingerprint: createHash("sha256").update(JSON.stringify(sources)).digest("hex"),
    };
}
