/** Shared process, digest and inventory helpers for isolated validation. */
import {spawn} from "node:child_process";
import {createHash} from "node:crypto";
import {createReadStream} from "node:fs";
import {writeFile} from "node:fs/promises";
import {dirname, posix, resolve} from "node:path";
import {fileURLToPath, pathToFileURL} from "node:url";

export const repository = resolve(
    dirname(fileURLToPath(import.meta.url)),
    "../..",
);
export const backupRoot = resolve(repository, ".local/hostinger/backups");
export const databaseImage =
    "supabase/postgres:17.6.1.136@sha256:f371b5f3f2ac0a05703f33d6e6134515fb2498cab708fb948a0aeb7481467c00";
// Existing backups remain recoverable after this explicitly reviewed same-major
// engine update. Never accept floating tags or an unreviewed source image.
export const reviewedDatabaseImages = new Map([
    [databaseImage, "17.6"],
    [
        "supabase/postgres:17.12.0.000@sha256:8630950b489ecc70563300180287a98c192a4a48f5ae00b4febdaeea1abe85de",
        "17.12",
    ],
]);
// Run a child with separate streams and bounded error output; resolve only after the process actually exits.
export function startCommand(
    program,
    args,
    {input, environment, errorFile} = {},
) {
    const child = spawn(program, args, {
        env: environment ?? process.env,
        stdio: ["pipe", "pipe", "pipe"],
    });
    let stderrBytes = 0;
    const privateErrors = [];
    child.stderr.on("data", (chunk) => {
        stderrBytes += chunk.length;
        if (errorFile && stderrBytes <= 1024 * 1024) privateErrors.push(chunk);
    });
    const completed = new Promise((accept, reject) => {
        child.once("error", () =>
            reject(new Error("Backup/restore command could not start.")),
        );
        child.once("close", async (code) => {
            if (code === 0) accept({stderrBytes});
            else {
                if (errorFile)
                    await writeFile(errorFile, Buffer.concat(privateErrors), {
                        mode: 0o600,
                    }).catch(() => {
                    });
                reject(
                    new Error("Backup/restore command failed; private output withheld."),
                );
            }
        });
    });
    // Attach immediately: a short-lived command failure must not become an unhandled
    // rejection before the stream consumer has started waiting for close.
    completed.catch(() => {
    });
    child.stdin.on("error", () => {
    });
    if (input !== undefined) child.stdin.end(input);
    else child.stdin.end();
    return {child, completed};
}

// Collect bounded command output and preserve its failure status.
export async function collectCommand(program, args, options = {}) {
    const {child, completed} = startCommand(program, args, options);
    const chunks = [];
    let bytes = 0;
    for await (const chunk of child.stdout) {
        bytes += chunk.length;
        if (bytes > 4 * 1024 * 1024) {
            child.kill();
            throw new Error("Backup/restore metadata exceeded its safe bound.");
        }
        chunks.push(chunk);
    }
    await completed;
    return Buffer.concat(chunks).toString("utf8").trim();
}

// Stream the entire artifact into its hash rather than loading large backups into memory.
export async function fileDigest(file) {
    const hash = createHash("sha256");
    let bytes = 0;
    for await (const chunk of createReadStream(file)) {
        hash.update(chunk);
        bytes += chunk.length;
    }
    return {sha256: hash.digest("hex"), bytes};
}

// Aggregate the line-oriented file inventory and verify its byte/hash fields.
export async function inventoryTotals(file) {
    let pending = "";
    let files = 0;
    let bytes = 0;
    const consume = (line) => {
        if (!line) return;
        const item = JSON.parse(line);
        if (
            typeof item.path !== "string" ||
            !item.path ||
            posix.isAbsolute(item.path) ||
            item.path === "." ||
            item.path.split("/").includes("..") ||
            !/^[a-f0-9]{64}$/.test(item.sha256) ||
            !Number.isSafeInteger(item.bytes) ||
            item.bytes < 0
        )
            throw new Error("Invalid private Storage inventory.");
        files++;
        bytes += item.bytes;
        if (!Number.isSafeInteger(bytes))
            throw new Error("Storage size exceeds numeric bounds.");
    };
    for await (const chunk of createReadStream(file, {encoding: "utf8"})) {
        pending += chunk;
        if (pending.length > 2 * 1024 * 1024)
            throw new Error("Storage inventory line exceeds its safe bound.");
        let newline;
        while ((newline = pending.indexOf("\n")) >= 0) {
            consume(pending.slice(0, newline));
            pending = pending.slice(newline + 1);
        }
    }
    consume(pending);
    return {files, bytes};
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
    console.error("This development command has been retired.");
    process.exitCode = 1;
}
