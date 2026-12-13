import { compareCommission } from "./commission-http-fixture.mjs";
import { quoteSql as q } from "./database.mjs";
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import { compareInvoiceHttp } from "./invoice-http-fixture.mjs";

export async function compareEarnings({
  database,
  sql,
  actor,
  owner,
  other,
  staff,
  company,
  old,
  owned,
  read,
  snapshot,
}) {
  const socket = process.env.PORTAL_INVOICE_DB_SOCKET;
  assert.ok(socket?.startsWith("/"));
  assert.match(database, /^finance_earnings_export_[0-9a-f]{32}$/);
  const role = "reader_" + database.slice(-32);
  await sql(
    readFileSync(
      new URL(
        "../../deploy/hostinger/finance/earnings-reader.sql",
        import.meta.url,
      ),
      "utf8",
    ),
  );
  assert.equal(
    await actor(other, "select count(*) from private.earning_claim_inputs"),
    "1",
  );
  assert.equal(
    await actor(company, "select count(*) from private.earning_claim_inputs"),
    "0",
  );
  assert.equal(
    await sql(
      "select has_table_privilege('anon','private.earning_claim_inputs','select')",
    ),
    "f",
  );
  await sql(
    `create role ${role} login noinherit nosuperuser nocreatedb nocreaterole noreplication nobypassrls`,
  );
  try {
    await sql(`grant authenticated to ${role} with inherit false`);
    await sql(
      readFileSync(
        new URL(
          "../../deploy/hostinger/finance/dashboard-reader.sql",
          import.meta.url,
        ),
        "utf8",
      ).replace(":'finance_reader'", q(role)),
    );
    const sessionIds = Object.fromEntries(
      [owner, other, staff, company].map((id) => [id, randomUUID()]),
    );
    await compareInvoiceHttp({
      binary: process.env.PORTAL_INVOICE_HTTP_PROBE,
      socket,
      database,
      role,
      sessionIds,
      exercise: async ({ check, token }) => {
        const full = "finance_earnings_snapshot",
          csv = "finance_earnings_export";
        const exact = { p_claim_id: old.at(-1).claim_id };
        const admin = token(staff, staff, "aal2");
        await check(token(owner), false, 200, [old.at(-1)], full, exact);
        await check(token(other), false, 200, [], full, exact);
        await check(token(owner), false, 200, old, full);
        await check(token(owner), false, 200, owned, csv);
        await check(admin, true, 200, await snapshot(staff, true), full);
        await check(admin, true, 200, await read(staff, true), csv);
        await check(token(company), false, 403, null, full);
        await check(token(owner), true, 403, null, csv);
        await check(token(owner), false, 400, null, csv, exact);
        await check(token(owner), false, 400, null, full, {
          p_claim_id: "bad",
        });
        const claim = await amendedCourse(sql, owner, staff);
        const compare = async (stage, reason) => {
          const rows = await snapshot(owner, false, claim);
          assert.equal(rows[0].stage, stage);
          assert.equal(rows[0].invoice_review_reason, reason);
          assert.equal(rows[0].total_amount, 5500.75);
          await check(token(owner), false, 200, rows, full, {
            p_claim_id: claim,
          });
        };
        await compare("completed", null);
        await sql(
          `update public.assignment_sessions set released_at=now() where claim_id=${q(claim)} and released_at is null`,
        );
        await compare("review", "partial_delivery");
        await compareCommission({
          sql,
          actor,
          owner,
          staff,
          company,
          admin,
          check,
          token,
        });
        await sql(
          `update public.profiles set active=false where id=${q(staff)}`,
        );
        await check(admin, true, 403, null, full);
        console.log(
          "PASS SQLx earnings and compact exports, personal and staff scopes, denied roles and exact claim",
        );
      },
    });
  } finally {
    await sql(`drop role ${role}`);
  }
}

async function amendedCourse(sql, owner, staff) {
  const claimId = randomUUID();
  const claim = q(claimId);
  const [job, archived, change, amendment] = Array.from({ length: 4 }, () =>
    q(randomUUID()),
  );
  await sql(`
 insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
 values(${job},'Fictional changed course','Fictional client','online','filled',100,100,'EUR','fixed_total','Test terms');
 insert into public.job_sessions(job_id,starts_at,ends_at) values(${job},'2024-01-03T08:00Z','2024-01-03T12:00Z');
 insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,amount,total_amount,currency,rate_unit,terms,terms_version)
 values(${claim},${job},${q(owner)},gen_random_uuid(),'confirmed',100,100,'EUR','fixed_total','Test terms',1);
 insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at,released_at)
 values(${archived},${claim},${q(owner)},'2024-01-02T08:00Z','2024-01-02T12:00Z',now()),
 (gen_random_uuid(),${claim},${q(owner)},'2024-01-03T08:00Z','2024-01-03T12:00Z',null);
 insert into private.assignment_change_requests(id,claim_id,requester_id,lecturer_id,reason,status,original,proposed,source_hash)
 values(${change},${claim},${q(staff)},${q(owner)},'Fictional replacement','applied','{}','{}','fixture');
 insert into private.assignment_amendments(id,claim_id,change_id,version,original,accepted,manager_id,lecturer_id)
 values(${amendment},${claim},${change},1,'{}','{"amount":5500.75,"total_amount":5500.75,"rate_unit":"fixed_total"}',${q(staff)},${q(owner)});
 insert into private.assignment_session_supersessions(session_id,amendment_id) values(${archived},${amendment});`);
  return claimId;
}
