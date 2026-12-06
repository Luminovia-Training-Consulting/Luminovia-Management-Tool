/** Bounded portal and private Storage exercise for an operator-owned disposable QA stack. */
import assert from "node:assert/strict";
import { createHash, randomBytes, randomUUID } from "node:crypto";
import { fileURLToPath } from "node:url";
import {
  testActorHeaders,
  withApiFixture,
} from "../../../scripts/testing/api.mjs";
import { command, projectConfig } from "../../../scripts/runtime-lib.mjs";
import { verifyLoopbackBindings } from "../../../scripts/runtime-network.mjs";

const rounds = 3;
const fileActorsPerRound = 2;
const fileBytes = 512 * 1024;
const timeoutMs = 10_000;
const uuid = /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i;
const appOrigin = "http://127.0.0.1:5273";
const forbiddenPorts = new Set([54321, 56321]);

/** Refuse development, previews and remote stores before reading credentials. */
export function loadExerciseTarget(
  { id, api, site },
  { mode, container, concurrency },
) {
  assert.equal(mode, "1", "Only a disposable portal QA run is eligible.");
  assert.match(id ?? "", /^luminovia-portal-test-[a-f0-9]{8}$/);
  assert.equal(container, `supabase_db_${id}`);
  assert.equal(site, appOrigin);
  assert.ok(
    Number.isInteger(api) &&
      api >= 1024 &&
      api <= 65535 &&
      !forbiddenPorts.has(api),
  );
  assert.ok(
    concurrency === 15 || concurrency === 25,
    "Choose exactly 15 or 25 QA sessions.",
  );
  return `http://127.0.0.1:${api}`;
}

/** Measure only the validated request and consumed response, excluding fixture setup. */
export async function sampleRequest(
  base,
  path,
  init,
  validate,
  requestTimeoutMs = timeoutMs,
) {
  const started = performance.now();
  const signal = AbortSignal.timeout(requestTimeoutMs);
  let error = null;
  let response;
  let value;
  try {
    const target = new URL(path, base);
    if (
      target.origin !== base ||
      target.protocol !== "http:" ||
      target.hostname !== "127.0.0.1"
    )
      throw new Error("Unexpected request origin");
    response = await fetch(target, { ...init, signal, redirect: "error" });
    if (response.status !== 200) error = `http_${response.status}`;
    else {
      value = await validate(response);
      if (!value) error = "response_check_failed";
    }
  } catch {
    error = signal.aborted
      ? "timeout"
      : response
        ? "response_check_failed"
        : "transport";
  } finally {
    if (response?.body && !response.bodyUsed)
      await response.body.cancel().catch(() => undefined);
  }
  return { durationMs: performance.now() - started, error, value };
}

/** Report nearest-rank percentiles for successful samples and all failures. */
export function summarizeSamples(samples) {
  const failures = {};
  const latencies = [];
  let bytes = 0;
  for (const sample of samples) {
    if (sample.error)
      failures[sample.error] = (failures[sample.error] ?? 0) + 1;
    else {
      latencies.push(sample.durationMs);
      bytes += sample.bytes ?? 0;
    }
  }
  latencies.sort((left, right) => left - right);
  const percentile = (fraction) =>
    latencies.length
      ? Math.round(
          latencies[Math.ceil(fraction * latencies.length) - 1] * 100,
        ) / 100
      : null;
  return {
    requests: samples.length,
    succeeded: latencies.length,
    failures,
    p50Ms: percentile(0.5),
    p95Ms: percentile(0.95),
    p99Ms: percentile(0.99),
    bytes,
  };
}

/** Remove only artifacts belonging to the fixture's newly created accounts. */
async function removeFixtureRows({ checked, service }, ownerIds) {
  if (!ownerIds.length) return;
  const documents = await checked(
    service.from("documents").select("id").in("owner_id", ownerIds),
  );
  const ids = documents.map(({ id }) => id);
  if (ids.length) {
    const versions = await checked(
      service
        .from("document_versions")
        .select("object_path")
        .in("document_id", ids),
    );
    const paths = versions.map(({ object_path }) => object_path);
    if (paths.length) {
      for (const bucket of ["portal-quarantine", "portal-clean"])
        await checked(service.storage.from(bucket).remove(paths));
    }
    await checked(
      service
        .from("documents")
        .update({ current_version_id: null })
        .in("id", ids),
    );
    await checked(
      service.from("document_versions").delete().in("document_id", ids),
    );
    await checked(service.from("documents").delete().in("id", ids));
  }
  await checked(
    service.from("personal_events").delete().in("user_id", ownerIds),
  );
}

/** Hash only the expected bounded private file bytes from the real gateway. */
async function checkDownloadedFile(response, expectedHash) {
  if (!response.body) return false;
  const hash = createHash("sha256");
  let bytes = 0;
  for await (const chunk of response.body) {
    bytes += chunk.byteLength;
    if (bytes > fileBytes) return false;
    hash.update(chunk);
  }
  return bytes === fileBytes && hash.digest("hex") === expectedHash;
}

/** Create isolated actor data before timing, then exercise the normal REST and Edge paths. */
async function runExercise(fixture, concurrency) {
  const { actor, checked, defer, service, url } = fixture;
  const participants = [];
  const ids = [];
  defer(() => removeFixtureRows(fixture, ids));
  const start = new Date(Date.now() + 24 * 60 * 60 * 1000);
  const ends = new Date(start.getTime() + 60 * 60 * 1000);
  const windowFrom = new Date(
    start.getTime() - 24 * 60 * 60 * 1000,
  ).toISOString();
  const windowUntil = new Date(
    start.getTime() + 6 * 24 * 60 * 60 * 1000,
  ).toISOString();
  for (let index = 0; index < concurrency; index++) {
    const person = await actor(`load-teacher-${index}`, "lecturer");
    ids.push(person.id);
    participants.push({
      id: person.id,
      event: randomUUID(),
      headers: await testActorHeaders(person, appOrigin),
    });
  }
  await checked(
    service.from("personal_events").insert(
      participants.map(({ id, event }) => ({
        id: event,
        user_id: id,
        title: "Fictional load calendar event",
        starts_at: start.toISOString(),
        ends_at: ends.toISOString(),
        time_zone: "UTC",
      })),
    ),
  );

  const data = randomBytes(fileBytes).toString("base64").slice(0, fileBytes);
  const expectedHash = createHash("sha256").update(data).digest("hex");
  const samples = {
    auth: [],
    marketplace: [],
    calendar: [],
    file_upload: [],
    file_download: [],
  };
  let inFlight = 0;
  let peakRequests = 0;
  let marketplaceRows = 0;
  const measure = async (name, path, options, validate, bytes = 0) => {
    inFlight++;
    peakRequests = Math.max(peakRequests, inFlight);
    try {
      const sample = await sampleRequest(url, path, options, validate);
      const { value, ...result } = sample;
      samples[name].push({ ...result, bytes });
      return result.error ? null : value;
    } finally {
      inFlight--;
    }
  };
  const fields = (headers, body) => ({
    method: "POST",
    headers: { ...headers, "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  const startedAt = new Date().toISOString();
  const wallStart = performance.now();
  for (let round = 0; round < rounds; round++) {
    await Promise.all(
      participants.map(async ({ id, event, headers }, index) => {
        await measure(
          "auth",
          "/auth/v1/user",
          { headers },
          async (response) => (await response.json()).id === id,
        );
        const marketplace = await measure(
          "marketplace",
          "/rest/v1/rpc/job_discovery",
          fields(headers, {
            p_filters: {},
            p_limit: 20,
          }),
          async (response) => {
            const body = await response.json();
            return Array.isArray(body?.items) && body.items.length <= 20
              ? body
              : null;
          },
        );
        marketplaceRows += marketplace?.items.length ?? 0;
        const params = new URLSearchParams({
          select: "id",
          user_id: `eq.${id}`,
          starts_at: `lt.${windowUntil}`,
          ends_at: `gt.${windowFrom}`,
          limit: "2",
        });
        await measure(
          "calendar",
          "/rest/v1/personal_events?" + params,
          { headers },
          async (response) => {
            const events = await response.json();
            return (
              Array.isArray(events) &&
              events.length === 1 &&
              events[0]?.id === event
            );
          },
        );
        if (
          index >= round * fileActorsPerRound &&
          index < (round + 1) * fileActorsPerRound
        ) {
          const body = new FormData();
          body.set(
            "file",
            new File([data], "fictional-load-material.txt", {
              type: "text/plain",
            }),
          );
          body.set("scope", "personal");
          body.set("kind", "material");
          body.set("client_id", randomUUID());
          const uploaded = await measure(
            "file_upload",
            "/functions/v1/files",
            { method: "POST", headers, body },
            async (response) => {
              const { document } = await response.json();
              return document?.status === "clean" &&
                document.owner_id === id &&
                uuid.test(document.id) &&
                uuid.test(document.current_version_id)
                ? document
                : null;
            },
            fileBytes,
          );
          if (uploaded)
            await measure(
              "file_download",
              "/functions/v1/files",
              fields(headers, {
                action: "download",
                id: uploaded.id,
                version_id: uploaded.current_version_id,
              }),
              (response) => checkDownloadedFile(response, expectedHash),
              fileBytes,
            );
        }
      }),
    );
  }
  return {
    scope: "owned_disposable_qa",
    startedAt,
    wallMs: Math.round(performance.now() - wallStart),
    sessions: concurrency,
    rounds,
    peakRequests,
    fileBytes,
    plannedTransfersPerDirection: rounds * fileActorsPerRound,
    marketplaceRows,
    operations: Object.fromEntries(
      Object.entries(samples).map(([name, values]) => [
        name,
        summarizeSamples(values),
      ]),
    ),
  };
}

/** Validate the currently running owned network and app route before enabling any test writes. */
async function runOwnedExercise() {
  assert.ok(
    process.env.NODE_USE_ENV_PROXY !== "1" &&
      !process.execArgv.includes("--use-env-proxy") &&
      !/\b--use-env-proxy\b/.test(process.env.NODE_OPTIONS ?? ""),
    "Fixture credentials require direct loopback requests.",
  );
  const config = projectConfig(process.cwd());
  const concurrency = Number(process.env.LUMINOVIA_QA_LOAD_SESSIONS ?? 15);
  const base = loadExerciseTarget(config, {
    mode: process.env.PORTAL_TEST_MODE,
    container: process.env.PORTAL_DB_CONTAINER,
    concurrency,
  });
  await verifyLoopbackBindings(config.id, { edge: true });
  const bound = await command(
    "docker",
    ["port", `supabase_kong_${config.id}`, "8000/tcp"],
    { quiet: true, timeoutMs: 10_000 },
  );
  assert.equal(
    bound.trim(),
    `127.0.0.1:${config.api}`,
    "Gateway must belong to this isolated project.",
  );
  process.loadEnvFile(".env.test.local");
  assert.equal(
    process.env.SUPABASE_URL,
    base,
    "Fixture credentials must belong to the isolated gateway.",
  );
  return withApiFixture((fixture) => runExercise(fixture, concurrency));
}

/** Emit aggregate evidence only after the fixture has completed and cleaned up. */
export async function runLoadCli() {
  try {
    const report = await runOwnedExercise();
    console.log(JSON.stringify(report, null, 2));
    if (
      Object.values(report.operations).some(
        ({ succeeded, requests }) => succeeded !== requests,
      ) ||
      report.operations.file_download.requests !==
        report.plannedTransfersPerDirection
    )
      process.exitCode = 1;
  } catch {
    // SDK and Docker diagnostics can contain local private data or capabilities.
    console.error(
      "QA load exercise did not finish. Check ownership, stack readiness, fixture setup and cleanup locally.",
    );
    process.exitCode = 1;
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) await runLoadCli();
