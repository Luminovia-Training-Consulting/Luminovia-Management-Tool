/** Run the published clients against the company integration HTTP contract on a disposable loopback server. */
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { createHash, randomBytes, randomUUID } from "node:crypto";
import { once } from "node:events";
import { createServer } from "node:http";
import { join } from "node:path";
import { test } from "node:test";
import { promisify } from "node:util";

const uuidRe = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const participantRe = /^LV-[0-9A-F]{4}(?:-[0-9A-F]{4}){4}$/;
const bearerRe = /^Bearer lvi_([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})_([0-9a-f]{64})$/;

/** Loopback HTTP adapter matching backend/src/company_integration.rs and company_http.rs. */
function createCompanyIntegrationHandler(dispatch, operate) {
  const reply = (status, body, extraHeaders = {}) =>
    Response.json(body, {
      status,
      headers: { "Cache-Control": "no-store", ...extraHeaders },
    });
  return async (request) => {
    const url = new URL(request.url);
    const routes = {
      "/functions/v1/company-integration": { op: "courses", method: "GET" },
      "/functions/v1/company-integration/enrolments": { op: "enrol", method: "POST" },
      "/functions/v1/company-integration/participation": { op: "report", method: "GET" },
    };
    const route = routes[url.pathname];
    if (!route) return reply(404, { error: "not_found" });
    if (request.method !== route.method) {
      return reply(405, { error: "method_not_allowed" }, { Allow: route.method });
    }
    if (request.headers.has("origin")) {
      return reply(403, { error: "origin_not_allowed" });
    }
    const auth = bearerRe.exec(request.headers.get("authorization") ?? "");
    if (!auth) return reply(401, { error: "invalid_credential" });
    const p_id = auth[1];
    const p_secret_hash = createHash("sha256").update(auth[2]).digest("hex");

    let result;
    if (route.op === "courses") {
      let limit = 25;
      let after = null;
      let seenLimit = false;
      let seenAfter = false;
      for (const [key, value] of url.searchParams) {
        if (key === "limit" && !seenLimit && /^(?:[1-9]|[1-4][0-9]|50)$/.test(value)) {
          seenLimit = true;
          limit = Number(value);
        } else if (key === "after" && !seenAfter && uuidRe.test(value)) {
          seenAfter = true;
          after = value;
        } else {
          return reply(400, { error: "invalid_query" });
        }
      }
      result = await dispatch({ p_id, p_secret_hash, p_limit: limit, p_after: after });
    } else if (route.op === "report") {
      const entries = [...url.searchParams.entries()];
      if (entries.length !== 1 || entries[0][0] !== "course_id" || !uuidRe.test(entries[0][1])) {
        return reply(400, { error: "invalid_request" });
      }
      result = await operate({
        p_id,
        p_secret_hash,
        p_action: "report",
        p_course_id: entries[0][1],
        p_participant_id: null,
      });
    } else {
      const media = (request.headers.get("content-type") ?? "").split(";")[0].trim().toLowerCase();
      if (url.search || media !== "application/json") {
        return reply(400, { error: "invalid_request" });
      }
      let body;
      try {
        body = await request.json();
      } catch {
        return reply(400, { error: "invalid_request" });
      }
      if (
        !body ||
        typeof body !== "object" ||
        Array.isArray(body) ||
        Object.keys(body).length !== 2 ||
        !uuidRe.test(body.course_id ?? "") ||
        !participantRe.test(body.participant_id ?? "")
      ) {
        return reply(400, { error: "invalid_request" });
      }
      result = await operate({
        p_id,
        p_secret_hash,
        p_action: "enrol",
        p_course_id: body.course_id,
        p_participant_id: body.participant_id,
      });
    }

    if (result.status === "ok") {
      if (route.op === "courses") {
        return reply(200, { items: result.items, next_cursor: result.next_cursor });
      }
      if (route.op === "enrol") {
        return reply(200, {
          course_id: result.course_id,
          participant_id: result.participant_id,
          status: "enrolled",
        });
      }
      return reply(200, {
        course_id: result.course_id,
        session_count: result.session_count,
        enrolled_count: result.enrolled_count,
        completed_count: result.completed_count,
      });
    }
    if (result.status === "denied") return reply(401, { error: "invalid_credential" });
    if (result.status === "rate_limited") {
      return reply(429, { error: "rate_limited" }, { "Retry-After": "60" });
    }
    if (result.status === "not_found") return reply(404, { error: "not_found" });
    if (result.status === "conflict") return reply(409, { error: "enrolment_unavailable" });
    return reply(400, { error: "invalid_request" });
  };
}

const exec = promisify(execFile);
const example = (extension) =>
  join(import.meta.dirname, "examples", `course-index.${extension}`);
const clients = {
  curl: ["bash", example("sh")],
  TypeScript: [process.execPath, "--experimental-strip-types", example("ts")],
};

test("course integration quickstarts use the scoped Edge routes and surface failures", async (t) => {
  const id = randomUUID();
  const secret = randomBytes(32).toString("hex");
  const activeCredential = `lvi_${id}_${secret}`;
  const retiredCredential = `lvi_${id}_${randomBytes(32).toString("hex")}`;
  const digest = createHash("sha256").update(secret).digest("hex");
  const fictionalCourse = (number) => ({
    id: `70d74920-1c6e-47f3-a258-${String(number).padStart(12, "0")}`,
    title: `Fictional course ${number}`,
    time_zone: "Europe/Berlin",
  });
  const ownCourses = Array.from({ length: 26 }, (_, index) =>
    fictionalCourse(index + 1),
  );
  const courses = [
    ...ownCourses.map((course) => ({
      course,
      company: "own",
      published: true,
    })),
    { course: fictionalCourse(27), company: "own", published: false },
    { course: fictionalCourse(28), company: "other", published: true },
  ];
  const enrolKey = randomUUID();
  const reportKey = randomUUID();
  const courseId = ownCourses[0].id;
  const participantId = "LV-1111-2222-3333-4444-5555";
  const enrolments = new Set();
  const handler = createCompanyIntegrationHandler(
    async (query) => {
      if (query.p_id !== id || query.p_secret_hash !== digest)
        return { status: "denied" };
      const remaining = courses
        .filter(
          ({ company, published, course }) =>
            company === "own" && published && course.id > (query.p_after ?? ""),
        )
        .map(({ course }) => course);
      const items = remaining.slice(0, query.p_limit);
      return {
        status: "ok",
        items,
        next_cursor: remaining.length > items.length ? items.at(-1).id : null,
      };
    },
    async (query) => {
      const allowedId = query.p_action === "enrol" ? enrolKey : reportKey;
      if (query.p_id !== allowedId || query.p_secret_hash !== digest)
        return { status: "denied" };
      if (query.p_course_id !== courseId) return { status: "not_found" };
      if (query.p_action === "enrol") {
        if (query.p_participant_id !== participantId)
          return { status: "conflict" };
        enrolments.add(query.p_participant_id);
        return {
          status: "ok",
          course_id: courseId,
          participant_id: participantId,
        };
      }
      return {
        status: "ok",
        course_id: courseId,
        session_count: 2,
        enrolled_count: enrolments.size,
        completed_count: 0,
      };
    },
  );

  let requestCount = 0;
  const server = createServer(async (request, reply) => {
    requestCount++;
    if (request.url.startsWith("/functions/")) {
      reply.writeHead(307, { Location: "/backend" + request.url });
      reply.end('{"error":"unexpected_redirect"}');
      return;
    }
    try {
      // Match the portal gateway's removal of /backend before dispatch.
      const chunks = [];
      for await (const chunk of request) chunks.push(chunk);
      const result = await handler(
        new Request(origin + request.url.replace(/^\/backend(?=\/)/, ""), {
          method: request.method,
          headers: request.headers,
          ...(chunks.length && { body: Buffer.concat(chunks) }),
        }),
      );
      reply.writeHead(result.status, Object.fromEntries(result.headers));
      reply.end(await result.text());
    } catch {
      reply.writeHead(500).end();
    }
  });
  t.after(() => new Promise((resolve) => server.close(resolve)));
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const origin = `http://127.0.0.1:${server.address().port}`;

  for (const [language, [program, ...args]] of Object.entries(clients)) {
    await t.test(language, async () => {
      const run = (key, { base = origin + "/backend/", cursor = [] } = {}) =>
        exec(program, [...args, ...cursor], {
          env: {
            PATH: process.env.PATH,
            LUMINOVIA_API_BASE_URL: base,
            LUMINOVIA_INTEGRATION_KEY: key,
          },
          timeout: 20_000,
        });
      const next = ownCourses[24].id;
      assert.deepEqual(JSON.parse((await run(activeCredential)).stdout), {
        items: ownCourses.slice(0, 25),
        next_cursor: next,
      });
      assert.deepEqual(
        JSON.parse((await run(activeCredential, { cursor: [next] })).stdout),
        { items: ownCourses.slice(25), next_cursor: null },
      );
      await assert.rejects(run(retiredCredential), (error) => {
        assert.equal(error.code, 1);
        assert.match(error.stderr, /HTTP 401/);
        assert.deepEqual(JSON.parse(error.stdout), {
          error: "invalid_credential",
        });
        return true;
      });

      const beforeRedirect = requestCount;
      await assert.rejects(run(activeCredential, { base: origin }), (error) => {
        assert.equal(error.code, 1);
        assert.match(error.stderr, /HTTP 307/);
        return true;
      });
      assert.equal(requestCount, beforeRedirect + 1);
    });
  }
  await t.test(
    "curl enrols idempotently and reads the result with a separate reporting key",
    async () => {
      const [program, ...args] = clients.curl;
      const run = (key, ...command) =>
        exec(program, [...args, ...command], {
          env: {
            PATH: process.env.PATH,
            LUMINOVIA_API_BASE_URL: origin + "/backend",
            LUMINOVIA_INTEGRATION_KEY: `lvi_${key}_${secret}`,
          },
          timeout: 20_000,
        });
      const enrolled = {
        status: "enrolled",
        course_id: courseId,
        participant_id: participantId,
      };
      for (let attempt = 0; attempt < 2; attempt++) {
        assert.deepEqual(
          JSON.parse(
            (await run(enrolKey, "enrol", courseId, participantId)).stdout,
          ),
          enrolled,
        );
      }
      assert.deepEqual(
        JSON.parse((await run(reportKey, "report", courseId)).stdout),
        {
          course_id: courseId,
          session_count: 2,
          enrolled_count: 1,
          completed_count: 0,
        },
      );
      await assert.rejects(run(enrolKey, "report", courseId), (error) => {
        assert.equal(error.code, 1);
        assert.match(error.stderr, /HTTP 401/);
        assert.deepEqual(JSON.parse(error.stdout), {
          error: "invalid_credential",
        });
        return true;
      });
      const beforeInvalidInput = requestCount;
      await assert.rejects(run(enrolKey, "enrol", courseId, "invalid-id"), {
        code: 2,
      });
      assert.equal(requestCount, beforeInvalidInput);
      await assert.rejects(
        run(reportKey, "report", ownCourses[1].id),
        (error) => {
          assert.equal(error.code, 1);
          assert.match(error.stderr, /HTTP 404/);
          assert.deepEqual(JSON.parse(error.stdout), { error: "not_found" });
          return true;
        },
      );
    },
  );
});
