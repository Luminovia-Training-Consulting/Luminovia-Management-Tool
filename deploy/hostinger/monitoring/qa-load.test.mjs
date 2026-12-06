/** Validate the diagnostic's isolation and real loopback transport at component level. */
import assert from "node:assert/strict";
import { createServer } from "node:http";
import { once } from "node:events";
import { test } from "node:test";
import {
  loadExerciseTarget,
  sampleRequest,
  summarizeSamples,
} from "./qa-load.mjs";

const project = {
  id: "luminovia-portal-test-9e1d3afd",
  api: 55321,
  site: "http://127.0.0.1:5273",
};
const inputs = {
  mode: "1",
  container: `supabase_db_${project.id}`,
  concurrency: 15,
};

test("refuses ordinary stacks, mismatched containers and unbounded concurrency", () => {
  assert.equal(loadExerciseTarget(project, inputs), "http://127.0.0.1:55321");
  assert.throws(() =>
    loadExerciseTarget({ ...project, id: "luminovia-portal" }, inputs),
  );
  assert.throws(() =>
    loadExerciseTarget(
      { ...project, site: "https://cms.luminovia.org" },
      inputs,
    ),
  );
  assert.throws(() => loadExerciseTarget({ ...project, api: 54321 }, inputs));
  assert.throws(() =>
    loadExerciseTarget(project, {
      ...inputs,
      container: "supabase_db_luminovia-portal",
    }),
  );
  assert.throws(() => loadExerciseTarget(project, { ...inputs, mode: "0" }));
  assert.throws(() =>
    loadExerciseTarget(project, { ...inputs, concurrency: 250 }),
  );
});

test("reports nearest-rank successful latencies, successful bytes and failed counts", () => {
  const samples = [
    { durationMs: 2, bytes: 640, error: null },
    { durationMs: 8, bytes: 640, error: null },
    { durationMs: 100, bytes: 640, error: "timeout" },
    { durationMs: 200, bytes: 640, error: "http_503" },
  ];
  assert.deepEqual(summarizeSamples(samples), {
    requests: 4,
    succeeded: 2,
    failures: { timeout: 1, http_503: 1 },
    p50Ms: 2,
    p95Ms: 8,
    p99Ms: 8,
    bytes: 1280,
  });
  assert.equal(summarizeSamples([]).p95Ms, null);
});

test("real local HTTP samples distinguish body, status and timeout outcomes", async () => {
  const payload = "Fictional local measurement bytes";
  const server = createServer((request, response) => {
    if (request.url === "/stall") return;
    if (request.url === "/maintenance") response.writeHead(503);
    if (request.url === "/redirect")
      response.writeHead(302, { Location: "https://example.invalid/" });
    response.end(payload);
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const base = `http://127.0.0.1:${server.address().port}`;
  try {
    const read = async (response) => (await response.text()) === payload;
    const responses = await Promise.all([
      ...Array.from({ length: 15 }, () =>
        sampleRequest(base, "/file", {}, read, 2000),
      ),
      sampleRequest(base, "/maintenance", {}, read),
      sampleRequest(base, "/stall", {}, read, 60),
      sampleRequest(base, "/file", {}, () => false),
      sampleRequest(base, "/redirect", {}, read),
      sampleRequest("https://example.invalid", "/", {}, read),
    ]);
    assert.deepEqual(
      responses.slice(15).map(({ error }) => error),
      [
        "http_503",
        "timeout",
        "response_check_failed",
        "transport",
        "transport",
      ],
    );
    assert.equal(summarizeSamples(responses).succeeded, 15);
    assert.ok(responses.every(({ durationMs }) => durationMs >= 0));
  } finally {
    server.closeAllConnections();
    const closed = once(server, "close");
    server.close();
    await closed;
  }
});
