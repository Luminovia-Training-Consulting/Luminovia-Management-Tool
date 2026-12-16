/** Selective test oracle for the original M3 and M4 reviews. */
import assert from "node:assert/strict";
import {resolve} from "node:path";
import {repository} from "../../../../deploy/hostinger/backup.mjs";
import {readBoundedOperatorFile} from "../../../../deploy/hostinger/restore-check.mjs";
import {migrationSources} from "../../../migration-history.mjs";

// Keep the reviewed archive in memory and open only the requested loose files.
export function reviewedMigrationFiles(root = repository) {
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
                await readBoundedOperatorFile(resolve(root, "supabase/migrations", name), maxBytes);
            assert(bytes.length <= maxBytes, "Reviewed migration exceeds the size limit.");
            return bytes;
        },
    };
}
