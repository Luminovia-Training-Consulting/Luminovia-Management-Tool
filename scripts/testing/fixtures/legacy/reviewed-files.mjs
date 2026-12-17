/** Selective test oracle for the original M3 and M4 reviews. */
import assert from "node:assert/strict";
import {lstat, readFile} from "node:fs/promises";
import {dirname, resolve} from "node:path";
import {fileURLToPath} from "node:url";
import {migrationSources} from "../../../migration-history.mjs";

const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), "../../../..");

async function readBoundedMigrationFile(path, maxBytes) {
    assert(Number.isSafeInteger(maxBytes) && maxBytes > 0, "Invalid migration size limit.");
    const info = await lstat(path);
    assert(!info.isSymbolicLink() && info.isFile(), "Reviewed migration must be a regular file.");
    assert(info.size <= maxBytes, "Reviewed migration exceeds the size limit.");
    const bytes = await readFile(path);
    assert(bytes.length <= maxBytes, "Reviewed migration exceeds the size limit.");
    return bytes;
}

// Keep the reviewed archive in memory and open only the requested loose files.
export function reviewedMigrationFiles(root = repoRoot) {
    const {archived, loose} = migrationSources(root);
    const names = [...archived.keys(), ...loose];
    const byVersion = new Map();
    for (const name of names) {
        if (!/^\d{14}_[a-z0-9_]+\.sql$/.test(name)) throw new Error("Invalid reviewed migration.");
        const version = name.slice(0, 14);
        assert(!byVersion.has(version), "Ambiguous or duplicate migration version.");
        byVersion.set(version, name);
    }
    return {
        names,
        nameFor(version) {
            assert.match(version, /^\d{14}$/);
            const name = byVersion.get(version);
            assert(name, "Applied migration source is missing or ambiguous.");
            return name;
        },
        async read(name, maxBytes = 10 * 1024 * 1024) {
            assert(typeof name === "string" && byVersion.get(name.slice(0, 14)) === name,
                "Missing or invalid reviewed migration.");
            const bytes = archived.get(name) ??
                await readBoundedMigrationFile(resolve(root, "supabase/migrations", name), maxBytes);
            assert(bytes.length <= maxBytes, "Reviewed migration exceeds the size limit.");
            return bytes;
        },
    };
}
