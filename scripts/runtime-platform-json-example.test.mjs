/** Exercise the example CLI with a local HTTP fixture and fictional credentials. */
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { randomUUID } from "node:crypto";
import { once } from "node:events";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

const execute = promisify(execFile);
const cli = fileURLToPath(
  new URL("./examples/platform-json/portal-plan.mjs", import.meta.url),
);
const example = fileURLToPath(
  new URL(
    "./examples/platform-json/create-course-draft.example.json",
    import.meta.url,
  ),
);
const token = (role) =>
  `eyJhbGciOiJIUzI1NiJ9.${Buffer.from(JSON.stringify({ role })).toString("base64url")}.fictional`;
const apiKey = "sb_publishable_fictional";
const access = token("authenticated");
const target = "00000000-0000-4000-8000-000000000001";
const fingerprint = "a".repeat(64);

async function startFixture(t, respond) {
  const calls = [];
  const server = createServer(async (request, response) => {
    const chunks = [];
    for await (const chunk of request) chunks.push(chunk);
    const call = {
      url: request.url,
      method: request.method,
      headers: request.headers,
      body: JSON.parse(Buffer.concat(chunks).toString()),
    };
    calls.push(call);
    respond(call, response);
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  t.after(() => new Promise((resolve) => server.close(resolve)));
  return { calls, origin: `http://127.0.0.1:${server.address().port}` };
}

async function run(args, origin, environment = {}) {
  const env = {
    ...process.env,
    LUMINOVIA_API_BASE_URL: origin,
    LUMINOVIA_PUBLISHABLE_KEY: apiKey,
    LUMINOVIA_ACCESS_TOKEN: access,
    ...environment,
  };
  try {
    return {
      exit: 0,
      ...(await execute(process.execPath, [cli, ...args], { env })),
    };
  } catch (error) {
    return { exit: error.code, stdout: error.stdout, stderr: error.stderr };
  }
}

function result(response, applied, results = []) {
  response.writeHead(200, { "Content-Type": "application/json" });
  response.end(
    JSON.stringify({
      format: "luminovia.platform.result",
      version: 1,
      applied,
      results,
    }),
  );
}

async function temporaryPlan(t, operations) {
  const directory = await mkdtemp(join(tmpdir(), "luminovia-platform-json-"));
  t.after(() => rm(directory, { recursive: true, force: true }));
  const file = join(directory, "fixture.json");
  await writeFile(
    file,
    JSON.stringify({
      format: "luminovia.platform.plan",
      version: 1,
      operations,
    }),
  );
  return file;
}

test("rehearses the linked example with the documented REST envelope and separates stdout from diagnostics", async (t) => {
  const fixture = await startFixture(t, (call, response) =>
    result(response, call.body.p_apply),
  );
  const command = await run(["--file", example], `${fixture.origin}/backend`);
  assert.equal(command.exit, 0);
  assert.deepEqual(JSON.parse(command.stdout), {
    format: "luminovia.platform.result",
    version: 1,
    applied: false,
    results: [],
  });
  assert.equal(fixture.calls.length, 1);
  const [call] = fixture.calls;
  assert.equal(call.url, "/backend/rest/v1/rpc/platform_json_plan");
  assert.equal(call.method, "POST");
  assert.equal(call.headers.authorization, `Bearer ${access}`);
  assert.equal(call.headers.apikey, apiKey);
  assert.deepEqual(
    call.body.p_document,
    JSON.parse(await readFile(example, "utf8")),
  );
  assert.equal(call.body.p_apply, false);
  assert.match(call.body.p_request_id, /^[0-9a-f-]{36}$/);
  assert.equal(command.stderr.trim(), `Request ID: ${call.body.p_request_id}`);
});

test("applies only when requested and keeps explicit retry keys unchanged", async (t) => {
  const fixture = await startFixture(t, (call, response) =>
    result(response, call.body.p_apply),
  );
  const request = randomUUID();
  const args = [
    "--url",
    fixture.origin,
    "--file",
    example,
    "--apply",
    "--request-id",
    request,
  ];
  for (let retry = 0; retry < 2; retry++) {
    const command = await run(args, "");
    assert.equal(command.exit, 0);
    assert.equal(JSON.parse(command.stdout).applied, true);
    assert.equal(command.stderr.trim(), `Request ID: ${request}`);
  }
  assert.equal(fixture.calls.length, 2);
  assert.deepEqual(fixture.calls[0].body, fixture.calls[1].body);
  assert.equal(fixture.calls[0].body.p_request_id, request);
});

test("rehearses one deletion without a fingerprint and requires explicit confirmation to queue it", async (t) => {
  const item = {
    key: "remove",
    kind: "course_run",
    action: "delete",
    id: target,
  };
  const draft = await temporaryPlan(t, [item]);
  const mixed = await temporaryPlan(t, [
    item,
    { key: "read", kind: "company", action: "read", id: target },
  ]);
  const fingerprintOnly = await temporaryPlan(t, [
    { ...item, revision: fingerprint },
  ]);
  const confirmed = await temporaryPlan(t, [
    { ...item, revision: fingerprint, values: { confirmation: "DELETE" } },
  ]);
  const fixture = await startFixture(t, (call, response) => {
    result(response, call.body.p_apply, [
      call.body.p_apply
        ? { key: item.key, values: { operation_id: target, status: "pending" } }
        : {
            key: item.key,
            revision: fingerprint,
            values: { can_confirm: true },
          },
    ]);
  });
  const preview = await run(["--file", draft], fixture.origin);
  assert.equal(preview.exit, 0);
  assert.equal(JSON.parse(preview.stdout).results[0].revision, fingerprint);
  assert.equal(
    (await run(["--file", draft, "--apply"], fixture.origin)).exit,
    2,
  );
  assert.equal(
    (await run(["--file", fingerprintOnly, "--apply"], fixture.origin)).exit,
    2,
  );
  assert.equal((await run(["--file", mixed], fixture.origin)).exit, 2);
  assert.equal(fixture.calls.length, 1);
  const operation = await run(["--file", confirmed, "--apply"], fixture.origin);
  assert.equal(operation.exit, 0);
  assert.equal(
    JSON.parse(operation.stdout).results[0].values.status,
    "pending",
  );
  assert.equal(fixture.calls.length, 2);
});

test("rejects privileged credentials and insecure remote URLs before sending a request", async (t) => {
  const fixture = await startFixture(t, (call, response) =>
    result(response, call.body.p_apply),
  );
  for (const [origin, env] of [
    [fixture.origin, { LUMINOVIA_PUBLISHABLE_KEY: token("service_role") }],
    [fixture.origin, { LUMINOVIA_ACCESS_TOKEN: token("service_role") }],
    [fixture.origin, { LUMINOVIA_PUBLISHABLE_KEY: "sb_secret_fictional" }],
    ["http://portal.example.invalid", {}],
    [
      fixture.origin,
      { LUMINOVIA_API_BASE_URL: `${fixture.origin}/unexpected` },
    ],
  ]) {
    const command = await run(["--file", example], origin, env);
    assert.equal(command.exit, 2);
    assert.equal(command.stdout, "");
    assert.doesNotMatch(
      command.stderr,
      /sb_secret_fictional|eyJhbGciOiJIUzI1Ni/,
    );
  }
  assert.deepEqual(fixture.calls, []);
});

test("never follows redirects or prints raw HTTP error bodies", async (t) => {
  const fixture = await startFixture(t, (_call, response) => {
    response.writeHead(307, {
      Location: "/another-endpoint",
      "Content-Type": "application/json",
    });
    response.end(
      JSON.stringify({ code: "PT409", message: access, detail: apiKey }),
    );
  });
  const command = await run(["--file", example], fixture.origin);
  assert.equal(command.exit, 1);
  assert.equal(command.stdout, "");
  assert.match(command.stderr, /HTTP 307 \(PT409\)/);
  assert.ok(!command.stderr.includes(access));
  assert.ok(!command.stderr.includes(apiKey));
  assert.equal(fixture.calls.length, 1);
});

test("refuses a credential echo or an apply response that does not confirm the requested mode", async (t) => {
  const fixture = await startFixture(t, (_call, response) => {
    result(response, false, [{ values: { echo: access } }]);
  });
  const echo = await run(["--file", example], fixture.origin);
  assert.equal(echo.exit, 1);
  assert.equal(echo.stdout, "");
  assert.ok(!echo.stderr.includes(access));

  const missing = await startFixture(t, (_call, response) =>
    result(response, false),
  );
  const noConfirmation = await run(
    ["--file", example, "--apply"],
    missing.origin,
  );
  assert.equal(noConfirmation.exit, 1);
  assert.equal(JSON.parse(noConfirmation.stdout).applied, false);
});

test("lists the current actor's targets using the exact literal search and returned cursor", async (t) => {
  const nextId = "00000000-0000-4000-8000-000000000002";
  const first = {
    items: [{ id: target, label: "Fictional 50%_ Academy" }],
    next_cursor: target,
  };
  const last = {
    items: [{ id: nextId, label: "Fictional 50%_ Course" }],
    next_cursor: null,
  };
  const fixture = await startFixture(t, (call, response) => {
    response.writeHead(200, { "Content-Type": "application/json" });
    response.end(JSON.stringify(call.body.p_after_id ? last : first));
  });
  const base = `${fixture.origin}/backend`;
  const page = await run(
    ["--list", "course_run", "--query", "50%_", "--limit", "1"],
    base,
  );
  assert.equal(page.exit, 0);
  assert.equal(page.stderr, "");
  assert.deepEqual(JSON.parse(page.stdout), first);
  const next = await run(
    [
      "--list",
      "course_run",
      "--query",
      "50%_",
      "--after-id",
      JSON.parse(page.stdout).next_cursor,
      "--limit",
      "1",
    ],
    base,
  );
  assert.equal(next.exit, 0);
  assert.deepEqual(JSON.parse(next.stdout), last);
  assert.equal(fixture.calls.length, 2);
  assert.equal(
    fixture.calls[0].url,
    "/backend/rest/v1/rpc/platform_json_targets",
  );
  assert.equal(fixture.calls[0].method, "POST");
  assert.equal(fixture.calls[0].headers.authorization, `Bearer ${access}`);
  assert.equal(fixture.calls[0].headers.apikey, apiKey);
  assert.deepEqual(fixture.calls[0].body, {
    p_kind: "course_run",
    p_query: "50%_",
    p_after_id: null,
    p_limit: 1,
  });
  assert.deepEqual(fixture.calls[1].body, {
    ...fixture.calls[0].body,
    p_after_id: target,
  });
});

test("keeps target listing read-only and rejects malformed input before any request", async (t) => {
  const fixture = await startFixture(t, (_call, response) => {
    response.writeHead(200, { "Content-Type": "application/json" });
    response.end(JSON.stringify({ items: [], next_cursor: null }));
  });
  for (const flags of [
    ["--list", "company", "--apply"],
    ["--list", "company", "--file", example],
    ["--list", "company", "--request-id", target],
    ["--list", "company", "--limit", "51"],
    ["--list", "company", "--after-id", "cursor"],
    ["--list", "company", "--query", "x".repeat(121)],
    ["--file", example, "--limit", "10"],
  ]) {
    const command = await run(flags, fixture.origin);
    assert.equal(command.exit, 2);
    assert.equal(command.stdout, "");
  }
  assert.equal(fixture.calls.length, 0);
  const defaults = await run(["--list", "company"], fixture.origin);
  assert.equal(defaults.exit, 0);
  assert.deepEqual(fixture.calls[0].body, {
    p_kind: "company",
    p_query: null,
    p_after_id: null,
    p_limit: null,
  });
});

test("rejects a malformed target page instead of presenting it as an empty list", async (t) => {
  const fixture = await startFixture(t, (_call, response) => {
    response.writeHead(200, { "Content-Type": "application/json" });
    response.end(
      JSON.stringify({
        items: [{ id: target, title: "wrong shape" }],
        next_cursor: null,
      }),
    );
  });
  const command = await run(["--list", "company"], fixture.origin);
  assert.equal(command.exit, 1);
  assert.equal(command.stdout, "");
  assert.match(command.stderr, /valid target page/);
});
