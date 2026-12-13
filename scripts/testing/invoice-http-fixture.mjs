/** Only for the disposable lecturer invoice database. GoTrue is a local stub
 * accepting exactly the synthetic bearer strings registered by this test. */
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { once } from "node:events";
import { mkdtemp, writeFile, rm } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";

async function listen(server) {
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  return "127.0.0.1:" + server.address().port;
}

export async function compareInvoiceHttp({
  exercise,
  binary,
  sessionIds,
  history,
  timeline,
  soon,
  legacy,
  late,
  socket,
  database,
  role,
  owner,
  staff,
  outsider,
  expected,
}) {
  assert.match(
    database,
    /^(?:lecturer_invoice_history|finance_earnings_export|staff_lecturer_finance)_[0-9a-f]{32}$/,
  );
  const credentials = await mkdtemp(join(tmpdir(), "invoice-http-"));
  const sessions = new Map();
  const requests = [];
  const auth = createServer((req, res) => {
    requests.push(req.url);
    const id = sessions.get(req.headers.authorization);
    if (
      req.url !== "/backend/auth/v1/user" ||
      !id ||
      req.headers.apikey !== "sb_publishable_loopback"
    ) {
      res.writeHead(401).end("private denial");
      return;
    }
    res.writeHead(200, { "content-type": "application/json" }).end(
      JSON.stringify({
        id,
        role: "authenticated",
        aud: "authenticated",
        is_anonymous: false,
      }),
    );
  });
  let child;
  try {
    const origin = "http://" + (await listen(auth)) + "/backend";
    const password = join(credentials, "password");
    await writeFile(password, randomUUID(), { mode: 0o600 });
    const reserved = createServer();
    const address = await listen(reserved);
    await new Promise((resolve) => reserved.close(resolve));
    child = spawn(binary, [], {
      env: {
        LUMINOVIA_API_BIND: address,
        ...(exercise ? { LUMINOVIA_DASHBOARD_SQLX: "1" } : {}),
        LUMINOVIA_FINANCE_SUPABASE_URL: origin,
        LUMINOVIA_FINANCE_PUBLISHABLE_KEY: "sb_publishable_loopback",
        LUMINOVIA_INVOICE_DB_SOCKET: socket,
        LUMINOVIA_INVOICE_DB_DATABASE: database,
        LUMINOVIA_INVOICE_DB_LOGIN: role,
        LUMINOVIA_INVOICE_DB_PASSWORD_FILE: password,
      },
      stdio: ["ignore", "ignore", "inherit"],
    });
    await once(child, "spawn");
    const url = "http://" + address;
    for (let i = 0; i < 100; i++) {
      assert.equal(child.exitCode, null, "invoice process exited");
      if (
        await fetch(url + "/health/live", {
          signal: AbortSignal.timeout(1000),
        }).then(
          (r) => r.ok,
          () => false,
        )
      )
        break;
      await sleep(50);
    }
    function token(id, sub = id, aal = "aal1") {
      const claims = {
        sub,
        role: "authenticated",
        aud: "authenticated",
        session_id: sessionIds[id],
        aal,
        exp: Math.floor(Date.now() / 1000) + 120,
        iss: origin + "/auth/v1",
      };
      const bearer =
        "Bearer fixture." +
        Buffer.from(JSON.stringify(claims)).toString("base64url") +
        "." +
        randomUUID();
      sessions.set(bearer, id);
      return bearer;
    }
    async function check(
      authorization,
      all,
      status,
      report,
      route = "invoice_history_overview",
      extra = {},
    ) {
      const result = await fetch(url + "/rest/v1/rpc/" + route, {
        method: "POST",
        headers: { authorization, "content-type": "application/json" },
        body: JSON.stringify({ p_all: all, ...extra }),
        signal: AbortSignal.timeout(6500),
      });
      assert.equal(result.status, status, route + " status " + result.status);
      assert.equal(result.headers.get("cache-control"), "no-store");
      const body = await result.json();
      if (status === 200) assert.deepEqual(body, report);
      else assert.deepEqual(Object.keys(body).sort(), ["code", "request_id"]);
    }
    if (exercise) return await exercise({ check, token });
    const privileged = token(staff, staff, "aal2");
    await check(privileged, true, 200, expected[0]);
    await check(token(owner), true, 403);
    await check(token(outsider), false, 200, expected[1]);
    await check(token(owner), false, 200, expected[2]);
    await check(privileged, false, 200, expected[3]);
    await check(token(owner, staff), true, 401);
    const invoice = { p_invoice_id: late };
    const receipt = legacy.filter((row) => row.id === late);
    assert.equal(receipt.length, 1);
    await check(token(owner), false, 200, receipt, "invoice_record", invoice);
    await check(privileged, true, 200, receipt, "invoice_record", invoice);
    await check(privileged, false, 200, [], "invoice_record", invoice);
    await check(token(outsider), false, 200, [], "invoice_record", invoice);
    await check(token(outsider), true, 403, null, "invoice_record", invoice);
    await check(token(owner), false, 200, legacy, "invoice_records");
    const cursor = legacy[39];
    await check(
      token(owner),
      false,
      200,
      legacy.slice(40, 80),
      "invoice_records",
      {
        p_page_limit: 40,
        p_before_at: cursor.created_at,
        p_before_id: cursor.id,
      },
    );
    await check(token(owner), false, 400, null, "invoice_records", {
      p_page_limit: 251,
    });
    await check(token(owner), false, 400, null, "invoice_record", {
      p_invoice_id: "invalid",
    });
    const route = "invoice_history";
    const day = { p_today: "2026-12-10" };
    await check(token(owner), false, 200, history[0], route, day);
    await check(token(owner), false, 200, history[1], route, {
      ...day,
      p_cursor: history[0].next_cursor,
    });
    await check(token(owner), false, 200, history[2], route, {
      ...day,
      p_filters: { search: "urgent %_!" },
    });
    await check(privileged, true, 200, history[3], route, {
      p_today: null,
      p_limit: 80,
    });
    await check(token(owner), false, 200, history[4], route, {
      ...day,
      p_filters: { label: "Inherited" },
    });
    await check(privileged, true, 200, history[5], route, day);
    await check(token(outsider), true, 403, null, route, day);
    await check(token(owner), false, 400, null, route, {
      p_today: "2026-02-29",
    });
    await check(token(owner), false, 400, null, route, { p_limit: 81 });
    const payments = "invoice_payments";
    await check(token(owner), undefined, 200, timeline, payments, invoice);
    await check(privileged, undefined, 200, timeline, payments, invoice);
    await check(token(owner), undefined, 200, [], payments, {
      p_invoice_id: soon,
    });
    await check(token(outsider), undefined, 403, null, payments, invoice);
    await check(token(owner), undefined, 403, null, payments, {
      p_invoice_id: randomUUID(),
    });
    await check(token(owner), true, 400, null, payments, invoice);
    await check(token(owner), undefined, 400, null, payments, {
      p_invoice_id: "bad",
    });
    sessions.delete(privileged);
    await check(privileged, true, 401);
    assert.deepEqual(requests, Array(26).fill("/backend/auth/v1/user"));
    console.log(
      "PASS HTTP to SQLx with simulated Auth, personal and staff scopes, mismatched and revoked sessions",
    );
  } finally {
    if (child?.pid && child.exitCode === null && child.signalCode === null) {
      const stopped = once(child, "exit");
      child.kill("SIGTERM");
      const timer = setTimeout(() => child.kill("SIGKILL"), 10000);
      await stopped.finally(() => clearTimeout(timer));
    }
    auth.closeAllConnections();
    auth.close();
    await rm(credentials, { recursive: true });
  }
}
