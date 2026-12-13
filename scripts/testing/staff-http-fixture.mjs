import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import { compareInvoiceHttp } from "./invoice-http-fixture.mjs";
import { quoteSql as q } from "./database.mjs";

export async function compareStaff({
  database,
  sql,
  admin,
  manager,
  lecturer,
  other,
  accounts,
  report,
  courses,
  first,
  last,
}) {
  assert.match(database, /^staff_lecturer_finance_[0-9a-f]{32}$/);
  const socket = process.env.PORTAL_INVOICE_DB_SOCKET;
  assert.ok(socket?.startsWith("/"));
  const role = "reader_" + database.slice(-32);
  await sql(
    `create role ${role} login noinherit nosuperuser nocreatedb nocreaterole noreplication nobypassrls`,
  );
  try {
    await sql(`grant authenticated to ${role} with inherit false`);
    for (const name of ["dashboard", "forecast", "staff"]) {
      await sql(
        readFileSync(
          new URL(
            "../../deploy/hostinger/finance/" + name + "-reader.sql",
            import.meta.url,
          ),
          "utf8",
        ).replace(":'finance_reader'", q(role)),
      );
    }
    const sessionIds = Object.fromEntries(
      [admin, manager, lecturer].map((id) => [id, randomUUID()]),
    );
    await compareInvoiceHttp({
      database,
      role,
      socket,
      sessionIds,
      binary: process.env.PORTAL_INVOICE_HTTP_PROBE,
      exercise: async ({ check, token }) => {
        const period = {
          p_lecturer_id: lecturer,
          p_from: "2026-03-29",
          p_until: "2026-04-02",
        };
        const search = { p_search: "  100% INStru  " };
        const path = "staff_lecturer_finance_";
        for (const who of [admin, manager]) {
          const auth = token(who);
          await check(
            auth,
            undefined,
            200,
            await accounts(who, search.p_search),
            path + "accounts",
            search,
          );
          await check(
            auth,
            undefined,
            200,
            await report(who),
            path + "report",
            period,
          );
          await check(
            auth,
            undefined,
            200,
            await courses(who),
            path + "assignments",
            period,
          );
        }
        const day = {
          p_lecturer_id: other,
          p_from: "2026-04-04",
          p_until: "2026-04-04",
        };
        await check(
          token(admin),
          undefined,
          200,
          first,
          path + "assignments",
          day,
        );
        await check(token(admin), undefined, 200, last, path + "assignments", {
          ...day,
          p_after_at: first.next_cursor.at,
          p_after_claim_id: first.next_cursor.claim_id,
        });
        await check(
          token(lecturer),
          undefined,
          403,
          null,
          path + "accounts",
          search,
        );
        await check(
          token(lecturer),
          undefined,
          403,
          null,
          path + "report",
          period,
        );
        await check(
          token(lecturer),
          undefined,
          403,
          null,
          path + "assignments",
          period,
        );
        await check(token(admin), undefined, 400, null, path + "report", {
          ...period,
          p_until: "2030-01-01",
        });
        await check(token(admin), undefined, 400, null, path + "assignments", {
          ...day,
          p_after_at: "2026-01-01T00:00:00Z",
          p_after_claim_id: first.next_cursor.claim_id,
        });
        // A previously valid bearer must immediately lose the management read.
        const managerToken = token(manager);
        await check(
          managerToken,
          undefined,
          200,
          await report(manager),
          path + "report",
          period,
        );
        await sql(
          "delete from public.role_permissions where role='management' and permission='finance.manage'",
        );
        await check(
          managerToken,
          undefined,
          403,
          null,
          path + "report",
          period,
        );
        await check(
          managerToken,
          undefined,
          403,
          null,
          path + "assignments",
          period,
        );
        await check(
          managerToken,
          undefined,
          403,
          null,
          path + "accounts",
          search,
        );
      },
    });
    console.log(
      "PASS direct lecturer accounts, monthly finance and assignment pages",
    );
  } finally {
    await sql(`drop role ${role}`);
  }
}
