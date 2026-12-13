import assert from "node:assert/strict";
import {mkdtemp, rm, writeFile} from "node:fs/promises";
import {tmpdir} from "node:os";
import {join} from "node:path";
import test from "node:test";
import {collectCommand, inventoryTotals} from "./backup.mjs";

test("inventory counts files and rejects traversal and unsafe byte totals", async (t) => {
    const directory = await mkdtemp(join(tmpdir(), "inventory-"));
    t.after(() => rm(directory, {recursive: true, force: true}));
    const file = join(directory, "objects");
    const item = (path, bytes) => JSON.stringify({path, bytes, sha256: "a".repeat(64)});
    await writeFile(file, [item("bucket/a", 4), item("bucket/b", 8)].join("\n"));
    assert.deepEqual(await inventoryTotals(file), {files: 2, bytes: 12});
    await writeFile(file, item("../outside", 4));
    await assert.rejects(inventoryTotals(file), /Invalid private Storage/);
    await writeFile(file, [item("a", Number.MAX_SAFE_INTEGER), item("b", 1)].join("\n"));
    await assert.rejects(inventoryTotals(file), /exceeds numeric bounds/);
});

test("command failures withhold private output", async () => {
    await assert.rejects(
        collectCommand(process.execPath, ["-e", "console.error('sensitive'); process.exit(1)"]),
        (error) => /private output withheld/.test(error.message) && !error.message.includes("sensitive"),
    );
});
