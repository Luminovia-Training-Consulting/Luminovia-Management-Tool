import assert from "node:assert/strict";
import test from "node:test";
import {downloadOfficialPackage} from "../deploy/lms-content/h5p/download.mjs";

test("retries temporary network and HTTP failures for the same bounded upstream request", async () => {
    const sample = Buffer.from("fictional archive bytes");
    const attempts = [];
    const delays = [];
    const result = await downloadOfficialPackage("H5P.TrueFalse", {
        request: async (url, options) => {
            assert.equal(url, "https://api.h5p.org/v1/content-types/H5P.TrueFalse");
            assert.equal(options.redirect, "error");
            assert(options.signal instanceof AbortSignal);
            attempts.push(url);
            if (attempts.length === 1) throw new TypeError("network interrupted");
            if (attempts.length === 2) return new Response(null, {status: 503});
            if (attempts.length === 3) return new Response(null, {status: 429});
            return new Response(sample);
        },
        pause: async (ms) => { delays.push(ms); },
    });
    assert.deepEqual(result, sample);
    assert.deepEqual(delays, [2000, 5000, 12000]);
    assert.equal(attempts.length, 4);
});

test("reports permanent upstream failures without retrying and limits repeated server failures", async () => {
    for (const [status, expectedAttempts] of [[404, 1], [503, 4]]) {
        let attempts = 0;
        await assert.rejects(
            downloadOfficialPackage("H5P.TrueFalse", {
                request: async () => {
                    attempts++;
                    return new Response(null, {status});
                },
                pause: async () => {},
            }),
            {message: `Upstream H5P package H5P.TrueFalse is unavailable (HTTP ${status})`},
        );
        assert.equal(attempts, expectedAttempts);
    }
});

test("an oversized upstream archive fails before it can enter the build", async () => {
    await assert.rejects(
        downloadOfficialPackage("H5P.TrueFalse", {
            request: async () => new Response(new Uint8Array(8 * 1024 * 1024 + 1)),
            pause: async () => assert.fail("size violations are not retried"),
        }),
        {name: "RangeError", message: "Upstream H5P package exceeds build bounds"},
    );
});
