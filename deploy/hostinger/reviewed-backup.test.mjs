import assert from "node:assert/strict";
import test from "node:test";
import {collectCommand} from "./backup.mjs";

test("command failures withhold private output", async () => {
    await assert.rejects(
        collectCommand(process.execPath, ["-e", "console.error('sensitive'); process.exit(1)"]),
        (error) => /private output withheld/.test(error.message) && !error.message.includes("sensitive"),
    );
});
