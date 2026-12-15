import {createHash} from "node:crypto";

/** Remove the reviewed Deno functions service from the native self-host compose plan. */
export function nativeComposePlan(source, health) {
    if (typeof source !== "string") throw new Error("Invalid self-host compose input.");
    const startMarker = "  # Portal Edge handlers use user JWTs for business permissions and separate server-only keys.\n  functions:\n";
    const endMarker = "  # Private API-key/routing boundary forwards only approved application services.\n  api-gw:\n";
    const first = source.indexOf(startMarker);
    const end = source.indexOf(endMarker, first + startMarker.length);
    if (first < 0 || end <= first || source.indexOf(startMarker, first + 1) !== -1 ||
        source.split("\n  functions:\n").length !== 2 ||
        /^  [a-z0-9_-]+:/m.test(source.slice(first + startMarker.length, end)) ||
        !source.slice(first, end).includes("image: supabase/edge-runtime:") ||
        !source.slice(first, end).includes("/home/deno/functions/main") ||
        !source.slice(first, end).includes("- deno-cache:/root/.cache/deno\n")) {
        throw new Error("Unexpected Deno functions compose boundary.");
    }
    let result = source.slice(0, first) + source.slice(end);
    const cache = "  deno-cache: null\n";
    if (result.split(cache).length !== 2) throw new Error("Unexpected Deno cache volume boundary.");
    result = result.replace(cache, "");
    if (/^  functions:\s*$/m.test(result) || result.includes("/home/deno/functions/") ||
        result.includes("deno-cache") || /supabase\/edge-runtime/.test(result)) {
        throw new Error("Deno functions references remain in native compose.");
    }
    return withoutLegacyScheduler(result, health);
}

/** Replace exactly the reviewed scheduler block, preserving the readiness intervals. */
function withoutLegacyScheduler(source, health) {
    const db = source.indexOf("\n  db:\n");
    const first = source.indexOf("    healthcheck:\n", db);
    const end = source.indexOf("      interval:", first);
    const command = source.slice(first, end);
    if (db < 0 || first < db || end <= first ||
        createHash("sha256").update(command).digest("hex") !== "10a884020e03cb458e89b58088dc3911d4e13ea6480df9894ad8fc4a7d98072e" ||
        !health.startsWith("    healthcheck:\n") || !health.endsWith("\n") ||
        !health.includes("pg_isready -U postgres -h localhost\n") ||
        !health.includes("PORTAL_RUST_STORAGE_ONLY") || /^  [^ ]/m.test(health)) {
        throw new Error("Unexpected database scheduler healthcheck boundary.");
    }
    const result = source.slice(0, first) + health + source.slice(end);
    if (/private\.ensure_|maintenance\.schedule|\bpsql\b/.test(result)) {
        throw new Error("Legacy scheduler healthcheck code remains.");
    }
    return result;
}
