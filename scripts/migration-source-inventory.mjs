/** Bind generated API documentation to the exact ordered SQL migration sources. */
import {execFile} from "node:child_process";
import {promisify} from "node:util";
import {resolve} from "node:path";
import {fileURLToPath} from "node:url";
import {migrationPlanner} from "./migration-history.mjs";

export {readMigrationFiles} from "./migration-history.mjs";

/** Calculate the public inventory without reading database or customer records. */
export async function readMigrationSourceInventory(directory) {
    const path = resolve(directory instanceof URL ? fileURLToPath(directory) : directory);
    const run = promisify(execFile);
    const {stdout} = await run(migrationPlanner(), ["source-inventory", path], {
        env: {}, timeout: 120000, maxBuffer: 4096,
    });
    const inventory = JSON.parse(stdout);
    return {...inventory, latestVersion: inventory.latestVersion ?? undefined};
}
