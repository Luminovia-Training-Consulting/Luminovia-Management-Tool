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
  const open = { ...course, title: "Future unassigned course" };
  await actor(
    staff,
    `select public.create_capacity_job(${q(JSON.stringify(open))}::jsonb,1,${q(randomUUID())},${q(org)},null)`,
  );
  await compareForecast({
    sql,
    actor,
    staff,
    owner,
    admin,
    token,
    check,
    org,
    company,
  });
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

async function compareForecast({
  org,
  company,
  sql,
  actor,
  staff,
  owner,
  admin,
  token,
  check,
}) {
  await sql(
    readFileSync(
      new URL(
        "../../deploy/hostinger/finance/forecast-reader.sql",
        import.meta.url,
      ),
      "utf8",
    ),
  );
  for (const view of ["forecast_claim_inputs", "forecast_payment_inputs"]) {
    assert.equal(
      await actor(staff, `select count(*) from private.${view}`),
      "0",
    );
  }
  const [doc, version, key, invoice] = Array.from({ length: 4 }, randomUUID);
  await sql(`
 update public.profiles set time_zone='Europe/Berlin' where id='${staff}';
 insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) values('${doc}','${owner}','${owner}','personal','invoice','Sample.pdf','application/pdf',100,'clean','${key}');
 insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status) values('${version}','${doc}','${owner}','${key}',1,'${owner}/${doc}/${version}','Sample.pdf','application/pdf',100,'${"1".repeat(64)}','clean');
 insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id) values('${invoice}','${owner}','FORE-1','2042-06-01','2042-07-14','EUR',100,'${version}',gen_random_uuid());
 insert into public.payment_records(invoice_id,amount,currency,paid_at,recorded_by,client_id) values('${invoice}',14.16,'EUR','2042-06-30T22:00:00Z','${staff}',gen_random_uuid());
 `);
  const instructor = owner,
    other = randomUUID(),
    template = randomUUID(),
    run = randomUUID();
  await sql(`
    insert into auth.users(id,email) values('${other}','${other}@example.invalid');
    insert into public.user_roles(user_id,role) values('${other}','lecturer');
    insert into public.course_templates(id,title) values('${template}','Internal sample');
    insert into public.course_runs(id,template_id,organisation_id) values('${run}','${template}','${org}');
    insert into private.client_course_requests(organisation_id,requested_by,client_id,payload)
    values('${org}','${company}',gen_random_uuid(),'{"currency":"EUR","gross_total_amount":100.04,"sessions":[{"starts_at":"2042-07-01T10:00:00Z"},{"starts_at":"2042-06-01T10:00:00Z"}]}');
  `);
  // Legacy internal staffing has one customer price, even when two lecturers
  // were confirmed. The later placement's lower ID must not take that price.
  const [internalJob, firstClaim, secondClaim] = [
    randomUUID(),
    "00000000-0000-4000-8000-000000000002",
    "00000000-0000-4000-8000-000000000001",
  ];
  await sql(`begin;
    alter table public.jobs disable trigger keep_single_lecturer_capacity;
    set constraints all immediate;
    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,
      amount,total_amount,currency,rate_unit,terms,company_internal,capacity,capacity_basis)
      values(${q(internalJob)},${q(run)},'Fictional internal course','Fictional school','online','filled',
        0,0,'EUR','fixed_total','Fictional retained placement',true,2,'per_position');
    alter table public.jobs enable trigger keep_single_lecturer_capacity;
    insert into private.company_lecturers(organisation_id,lecturer_id) values (${q(org)},${q(instructor)}),(${q(org)},${q(other)});
    alter table public.job_claims disable trigger claim_capacity_guard;
    insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)
      values (${q(firstClaim)},${q(internalJob)},${q(instructor)},${q(randomUUID())},0,0,'EUR','fixed_total','Fictional retained placement',1),
        (${q(secondClaim)},${q(internalJob)},${q(other)},${q(randomUUID())},0,0,'EUR','fixed_total','Fictional retained placement',1);
    alter table public.job_claims enable trigger claim_capacity_guard;
    insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)
      values (${q(firstClaim)},${q(instructor)},'2042-06-11T08:00:00Z','2042-06-11T10:00:00Z'),
        (${q(secondClaim)},${q(other)},'2042-07-12T08:00:00Z','2042-07-12T10:00:00Z');
    insert into private.internal_course_revenue(job_id,amount) values (${q(internalJob)},5250);
    commit;`);
  await sql(
    readFileSync(
      new URL(
        "../../deploy/hostinger/finance/staff-reader.sql",
        import.meta.url,
      ),
      "utf8",
    ),
  );
  const staffSamples = [];
  for (const id of [owner, other]) {
    for (const kind of ["report", "assignments"]) {
      const route = "staff_lecturer_finance_" + kind;
      const args = {
        p_lecturer_id: id,
        p_from: "2042-06-01",
        p_until: "2042-07-31",
      };
      const expected = JSON.parse(
        await actor(
          staff,
          `select public.${route}(${q(id)},'2042-06-01','2042-07-31')`,
        ),
      );
      staffSamples.push([route, args, expected]);
    }
  }
  await sql(
    "drop function public.staff_lecturer_finance_report(uuid,date,date);drop function public.staff_lecturer_finance_assignments(uuid,date,date,timestamptz,uuid);drop function public.staff_lecturer_finance_accounts(text)",
  );
  for (const [route, args, expected] of staffSamples)
    await check(admin, undefined, 200, expected, route, args);
  const route = "finance_forecast";
  const samples = [];
  for (const projection of [
    "confirmed",
    "browser_confirmed",
    "browser_payments",
    "full",
  ]) {
    const args = {
      p_from: "2042-05-15",
      p_until: "2042-08-01",
      p_projection: projection,
      p_pipeline_probability: projection === "full" ? 0.375 : 0,
    };
    const expected = JSON.parse(
      await actor(
        staff,
        `select public.finance_forecast('2042-05-15','2042-08-01',${q(projection)}::text,${args.p_pipeline_probability})`,
      ),
    );
    assert.equal(expected.months[1].accepted_lecturer_cost, 960.3);
    assert.equal(
      expected.months[2].lecturer_invoice_payments,
      projection === "browser_payments" || projection === "full" ? 14.16 : 0,
    );
    assert.equal(expected.confirmed_course_count, 2);
    assert.equal(expected.confirmed_assignment_count, 3);
    assert.equal(expected.months[1].accepted_gross_known, 6484.56);
    if (projection === "full") {
      assert.equal(expected.months[1].pipeline_margin_known, 102.85);
      assert.equal(expected.months[1].pipeline_gross_known, 500.48);
    }
    samples.push([args, expected]);
  }
  const july = {
    p_from: "2042-07-01",
    p_until: "2042-08-01",
    p_projection: "confirmed",
  };
  const later = JSON.parse(
    await actor(
      staff,
      "select public.finance_forecast('2042-07-01','2042-08-01','confirmed'::text,0)",
    ),
  );
  assert.equal(later.months[0].accepted_gross_known, 0);
  assert.equal(later.confirmed_assignment_count, 1);
  samples.push([july, later]);
  await sql(
    "drop function public.finance_forecast(date,date,text,numeric);drop function public.finance_forecast(date,date,numeric)",
  );
  for (const [args, expected] of samples)
    await check(admin, undefined, 200, expected, route, args);
  await check(token(owner), undefined, 403, null, route, samples[0][0]);
  console.log(
    "PASS direct monthly costs, gross, margins and Berlin payment boundaries without forecast RPC",
  );
}
