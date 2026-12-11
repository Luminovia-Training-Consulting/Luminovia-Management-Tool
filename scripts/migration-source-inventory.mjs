/** Bind generated API documentation to the exact ordered SQL migration sources. */
import {createHash} from "node:crypto";
import {readdir, readFile} from "node:fs/promises";

/** Calculate the public inventory without reading database or customer records. */
export async function readMigrationSourceInventory(directory) {
    const migrations = (await readdir(directory))
        .filter((name) => name.endsWith(".sql"))
        .sort();
    const sources = await Promise.all(migrations.map(async (name) => ({
        version: name.slice(0, 14),
        sha256: createHash("sha256")
            .update(await readFile(new URL(name, directory)))
            .digest("hex"),
    })));
    return {
        count: sources.length,
        latestVersion: sources.at(-1)?.version,
        fingerprint: createHash("sha256").update(JSON.stringify(sources)).digest("hex"),
    };
}
