import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import { quoteSql as q } from "./database.mjs";
import { takeoverLecturerFixtures } from "./takeover-fixtures.mjs";

export async function compareCommission({
  sql,
  actor,
  owner,
  staff,
  company,
  admin,
  check,
  token,
}) {
  await sql(
    readFileSync(
      new URL(
        "../../deploy/hostinger/finance/commission-reader.sql",
        import.meta.url,
      ),
      "utf8",
    ),
  );
  for (const view of ["commission_claim_inputs", "commission_slot_inputs"]) {
    assert.equal(
      await sql(
        `select has_table_privilege('anon','private.${view}','select')`,
      ),
      "f",
    );
  }
  const report = "commission_report_snapshot",
    detail = "job_commission_report";
  const org = randomUUID();
  const snapshot = async (id) =>
    JSON.parse(
      await actor(
        staff,
        `select public.commission_report_snapshot(${id ? q(id) : "null"})`,
      ),
    );
  await sql(
    `insert into public.organisations(id,name) values(${q(org)},'Fictional commission customer')`,
  );
  const course = {
    title: "Fictional daily split",
    description: "Fictional schedule",
    time_zone: "Europe/Berlin",
    delivery_type: "online",
    gross_amount: 1234.56,
    gross_total_amount: 1234.56,
    currency: "EUR",
    rate_unit: "fixed_total",
    status: "published",
    terms: "Fictional contract",
    requires_contract: false,
    topic_ids: [],
    platform_share_per_teaching_day: 137.13,
    sessions: [
      {
        starts_at: "2042-06-07T08:00:00+02:00",
        ends_at: "2042-06-07T10:00:00+02:00",
      },
      {
        starts_at: "2042-06-07T23:30:00+02:00",
        ends_at: "2042-06-08T00:00:00+02:00",
      },
      {
        starts_at: "2042-06-09T08:00:00+02:00",
        ends_at: "2042-06-09T10:00:00+02:00",
      },
    ],
  };
  const job = await actor(
    staff,
    `select public.create_capacity_job(${q(JSON.stringify(course))}::jsonb,1,${q(randomUUID())},${q(org)},null)`,
  );
  const args = { p_job_id: job };
  const compare = async (accepted) => {
    const expected = await snapshot(org);
    assert.equal(expected.length, 1);
    assert.equal(expected[0].platform_total_amount, 274.26);
    assert.equal(expected[0].lecturer_net_total_amount, 960.3);
    assert.equal(expected[0].lecturer_id, accepted ? owner : null);
    await check(admin, undefined, 200, expected, detail, args);
    await check(
      admin,
      undefined,
      200,
      expected,
      detail + "?order=claim_id.asc",
      args,
    );
    await check(
      admin,
      undefined,
      400,
      null,
      detail + "?order=claim_id.desc",
      args,
    );
    await check(admin, undefined, 200, expected, report, {
      p_organisation_id: org,
    });
  };
  await compare(false);
  await check(admin, undefined, 200, await snapshot(null), report);
  await check(admin, undefined, 200, [], detail, { p_job_id: randomUUID() });
  await check(admin, undefined, 400, null, detail, { p_job_id: null });
  await check(admin, true, 400, null, report);
  await takeoverLecturerFixtures(sql, [owner]);
  const offer = JSON.parse(
    await actor(owner, `select public.job_detail(${q(job)})`),
  );
  await actor(
    owner,
    `select public.claim_job(${q(job)},${q(randomUUID())},${offer.terms_version})`,
  );
  await compare(true);
  await sql(
    `insert into public.client_organisation_memberships(user_id,organisation_id) values(${q(company)},${q(org)})`,
  );
  assert.equal(
    await actor(
      company,
      "select count(*) from private.dashboard_company_inputs",
    ),
    "0",
  );
  assert.equal(
    await actor(company, "select count(*) from private.dashboard_memberships"),
    "0",
  );
  const samples = new Map();
  for (const id of [owner, staff, company]) {
    const summary = JSON.parse(
      await actor(
        id,
        "select coalesce(jsonb_agg(x),'[]') from public.dashboard_financial_summary() x",
      ),
    );
    const eur = summary.find((row) => row.currency === "EUR");
    assert.equal(
      eur.amount,
      id === owner ? 960.3 : id === staff ? 274.26 : 1234.56,
    );
    samples.set(id, summary);
  }
  // The SQLx reader must work without the dashboard or commission settings RPCs.
  await sql(
    "drop function public.dashboard_financial_summary(text);drop function public.dashboard_financial_summary();drop function public.commission_access()",
  );
  for (const [id, expected] of samples) {
    const auth = id === staff ? admin : token(id);
    await check(auth, undefined, 200, expected, "dashboard_financial_summary", {
      p_projection: "inputs",
    });
  }
  const dashboard = "dashboard_financial_summary";
  await sql(
    `update public.organisations set archived_at=now() where id=${q(org)}`,
  );
  await check(token(company), undefined, 200, [], dashboard);
  await sql(
    `update public.organisations set archived_at=null where id=${q(org)}`,
  );
  await check(token(company), undefined, 200, samples.get(company), dashboard);
  await sql(
    `update public.client_organisation_memberships set removed_at=now() where user_id=${q(company)}`,
  );
  await check(
    token(company),
    undefined,
    200,
    [],
    "dashboard_financial_summary",
  );
  // A dual-role account with no active company must keep its own earnings.
  await sql(`insert into public.user_roles(user_id,role) values(${q(owner)},'client');
    insert into public.client_organisation_memberships(user_id,organisation_id) values(${q(owner)},${q(org)})`);
  await check(token(owner), undefined, 200, samples.get(company), dashboard);
  await sql(
    `update public.client_organisation_memberships set removed_at=now() where user_id=${q(owner)}`,
  );
  await check(token(owner), undefined, 200, samples.get(owner), dashboard);
  console.log(
    "PASS direct role totals without dashboard and commission settings RPCs, including dual roles and revocations",
  );
  for (const id of [owner, company]) {
    await check(token(id), undefined, 403, null, detail, args);
    await check(token(id), undefined, 403, null, report);
    assert.equal(
      await actor(id, "select count(*) from private.commission_claim_inputs"),
      "0",
    );
    assert.equal(
      await actor(id, "select count(*) from private.commission_slot_inputs"),
      "0",
    );
  }
  console.log(
    "PASS gross report, accepted ledger, open daily offer, midnight, hidden gross and legacy net-only rows",
  );
}
