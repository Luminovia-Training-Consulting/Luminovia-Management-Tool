import assert from "node:assert/strict";
import {withRequestLogging} from "./request-logging.ts";

Deno.test("correlates Edge Function outcomes without reading private request or error data", async () => {
    const events: string[] = [];
    const {info, warn, error} = console;
    console.info = console.warn = console.error = (message) => {
        events.push(String(message));
    };
    try {
        const request = () => new Request("https://portal.example.invalid/PrivatePath?private_token=value", {
            method: "POST",
            headers: {Authorization: "Bearer sample-secret"},
            body: "private body",
        });
        const response = new Response("private result", {status: 403});
        assert.equal(await withRequestLogging("files", () => response)(request()), response);
        await assert.rejects(async () => {
            await withRequestLogging("files", () => {
                throw new Error("private exception");
            })(request());
        }, /private exception/);
        const [started, completed, failedStart, failed] = events.map((record) => JSON.parse(record));
        assert.equal(started.event, "request_started");
        assert.equal(completed.event, "request_completed");
        assert.equal(completed.status, 403);
        assert.equal(completed.request_id, started.request_id);
        assert.equal(failed.event, "request_failed");
        assert.equal(failed.request_id, failedStart.request_id);
        assert.notEqual(completed.request_id, failed.request_id);
        assert.ok(completed.duration_ms >= 0 && failed.duration_ms >= 0);
        assert.doesNotMatch(events.join("\n"), /private|sample-secret|PrivatePath/);
    } finally {
        console.info = info;
        console.warn = warn;
        console.error = error;
    }
});
