/** Exercise the actual Caddy backend route with isolated HTTP and Unix listeners. */
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
const root = await mkdtemp(join(tmpdir(), "finance-"));
const gateway = createServer((_, res) => res.end("gateway"));
const rust = createServer((req, res) => {
  assert.equal(req.headers.authorization, "Bearer fixture");
  assert.equal(req.headers.cookie, undefined);
  assert.equal(req.headers.apikey, undefined);
  res.end(req.url);
});
const port = async (server) => {
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  return "127.0.0.1:" + server.address().port;
};
try {
  const upstream = await port(gateway);
  rust.listen(join(root, ".platform-finance.sock"));
  await once(rust, "listening");
  const template = await readFile(
    new URL("../../deploy/hostinger/Caddyfile", import.meta.url),
    "utf8",
  );
  for (const enabled of ["0", "1"]) {
    const reservation = createServer();
    const address = await port(reservation);
    reservation.close();
    const file = join(root, "Caddyfile");
    await writeFile(
      file,
      template
        .slice(0, template.indexOf("\n# Legacy public entry points"))
        .replaceAll("{$PORTAL_DOMAIN}", "http://" + address)
        .replaceAll("/srv", root)
        .replaceAll("{$PORTAL_API_UPSTREAM:api:8000}", upstream),
    );
    const child = spawn(
      resolve(process.argv[2]),
      ["run", "--adapter", "caddyfile", "--config", file],
      {
        env: {
          XDG_DATA_HOME: root,
          XDG_CONFIG_HOME: root,
          PORTAL_RUST_FINANCE: enabled,
        },
        stdio: ["ignore", "ignore", "inherit"],
      },
    );
    const end = once(child, "close");
    try {
      const call = async (path, method = "POST") =>
        fetch("http://" + address + "/backend/rest/v1/rpc/" + path, {
          method,
          headers: {
            Authorization: "Bearer fixture",
            cookie: "x=y",
            apikey: "test",
          },
          signal: AbortSignal.timeout(2000),
        });
      for (let n = 0; ; n++) {
        try {
          assert.equal(await (await call("write")).text(), "gateway");
          break;
        } catch (error) {
          if (n > 50 || child.exitCode !== null) throw error;
          await sleep(30);
        }
      }
      for (const name of [
        "invoice_history_overview",
        "invoice_history",
        "invoice_payments",
        "invoice_record",
        "invoice_records",
        "dashboard_financial_summary",
        "finance_forecast",
        "staff_lecturer_finance_accounts",
        "staff_lecturer_finance_assignments",
        "staff_lecturer_finance_report",
        "commission_report_snapshot",
        "job_commission_report?order=claim_id.asc",
        "finance_earnings_snapshot",
        "finance_earnings_export",
      ]) {
        const r = await call(name);
        assert.match(r.headers.get("cache-control"), /no-store/);
        assert.equal(
          await r.text(),
          enabled === "1" ? "/rest/v1/rpc/" + name : "gateway",
        );
      }
      assert.equal(
        await (await call("record_invoice_payment")).text(),
        "gateway",
      );
      assert.equal(
        await (await call("invoice_record", "OPTIONS")).text(),
        "gateway",
      );
      await writeFile(join(root, "maintenance.enabled"), "");
      assert.equal((await call("invoice_record")).status, 503);
      await rm(join(root, "maintenance.enabled"));
      if (enabled === "1") {
        rust.close();
        rust.closeAllConnections();
        assert.equal((await call("invoice_record")).status, 502);
      }
    } finally {
      child.kill();
      await end;
    }
  }
  console.log(
    "PASS Caddy finance routing, rollback, maintenance, closed socket, headers and write isolation",
  );
} finally {
  gateway.close();
  gateway.closeAllConnections();
  rust.close();
  rust.closeAllConnections();
  await rm(root, { recursive: true, force: true });
}
