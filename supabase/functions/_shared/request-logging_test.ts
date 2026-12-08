/** Prove request diagnostics correlate expected outcomes and contain unexpected errors. */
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
        // A rejected handler must become a response before the runtime's default error logger.
        const upstreamError = new Error("private exception", {
            cause: new Error("private provider detail"),
        });
        const rejectRequest = () => Promise.reject(upstreamError);
        const failure = await withRequestLogging("files", rejectRequest)(request());
        assert.equal(failure.status, 500);
        assert.equal(await failure.text(), "Internal Server Error");
        assert.equal(failure.headers.get("cache-control"), "no-store, private");
        const [started, completed, failedStart, failed] = events.map((record) => JSON.parse(record));
        assert.equal(started.event, "request_started");
        assert.equal(completed.event, "request_completed");
        assert.equal(completed.status, 403);
        assert.equal(completed.request_id, started.request_id);
        assert.equal(failed.event, "request_failed");
        assert.equal(failed.status, failure.status);
        assert.equal(failed.request_id, failedStart.request_id);
        assert.equal(failure.headers.get("x-request-id"), failed.request_id);
        assert.notEqual(completed.request_id, failed.request_id);
        assert.ok(completed.duration_ms >= 0 && failed.duration_ms >= 0);
        assert.doesNotMatch(events.join("\n"), /private|sample-secret|PrivatePath/);
    } finally {
        console.info = info;
        console.warn = warn;
        console.error = error;
    }
});
