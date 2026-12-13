/** Prove individual finance projections, local date boundaries and access in fictional PostgreSQL fixtures. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("staff_lecturer_finance", async ({ sql, actor, database }) => {
  const [admin, manager, lecturer, other, inactive, customer, organisation, contract, correction] =
    Array.from({ length: 9 }, randomUUID);
  const roles = [
    [admin, "admin"], [manager, "management"], [lecturer, "lecturer"],
    [other, "senior_lecturer"], [inactive, "lecturer"], [customer, "client"],
  ];
  const lecturerName = "Fictional 100% Instructor";
  await sql(`insert into auth.users(id,email)
    values ${roles.map(([id]) => `(${q(id)},${q(id + "@example.invalid")})`).join(",")};
    insert into public.user_roles(user_id,role)
    values ${roles.map(([id,role]) => `(${q(id)},${q(role)})`).join(",")};
    update public.profiles set time_zone='Europe/Berlin' where id in (${q(admin)},${q(manager)});
    update public.profiles set display_name=${q(lecturerName)} where id=${q(lecturer)};
    update public.profiles set display_name='Fictional 100X Instructor' where id=${q(other)};
    update public.profiles set active=false,display_name='Fictional inactive instructor' where id=${q(inactive)};
    insert into public.organisations(id,name) values (${q(organisation)},'Fictional analytics customer');
    insert into public.client_organisation_memberships(user_id,organisation_id)
    values (${q(customer)},${q(organisation)});
    insert into public.contracts(id,user_id,status,effective_from,version)
    values (${q(contract)},${q(lecturer)},'active','2026-01-01T00:00Z',1);
    with users as materialized (select gen_random_uuid() id, seq from generate_series(1,51) seq),
    added as (insert into auth.users(id,email) select id,id||'@example.invalid' from users returning id)
    insert into public.user_roles(user_id,role) select id,'lecturer' from added;`);

  /** Accepted position and its owned teaching session, independent of financial settlement. */
  async function assignment({ owner = lecturer, currency = "EUR", amount = 100.25,
    from, until, status = "confirmed", gross, title = "Fictional assignment" }) {
    const [job, claim] = [randomUUID(),randomUUID()];
    await sql(`insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
      values (${q(job)},${q(title)},'Fictional customer','online','filled',${amount},${amount},${q(currency)},'fixed_total','Fictional accepted terms');
      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,amount,total_amount,currency,rate_unit,terms,terms_version)
      values (${q(claim)},${q(job)},${q(owner)},${q(randomUUID())},${q(status)},${amount},${amount},${q(currency)},'fixed_total','Fictional accepted terms',1);
      insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)
      values (${q(claim)},${q(owner)},${q(from)},${q(until)});`);
    if (gross !== undefined) {
      await sql(`insert into private.job_commission_offers(job_id,organisation_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,
          lecturer_net_amount,lecturer_net_total_amount,currency,pricing_mode)
        values (${q(job)},${q(organisation)},${gross},${gross},50,${gross-amount},${amount},${amount},${q(currency)},'legacy');
        insert into private.claim_revenue_ledger(claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency)
        values (${q(claim)},${q(job)},${q(organisation)},${q(owner)},${gross},${gross},50,${gross-amount},${amount},${amount},${q(currency)});`);
    }
    return claim;
  }

  // Berlin jumps from UTC+1 to UTC+2 during the first block; March and April
  // split the next session at midnight without counting its fee twice.
  const dst = await assignment({ from: "2026-03-28T22:30:00Z", until: "2026-03-29T01:30:00Z", amount: 75, title: "Overnight course" });
  const claim = await assignment({ from: "2026-03-31T21:30:00Z", until: "2026-03-31T22:30:00Z", gross: 170.25, title: "Cross-month course" });
  await sql(`insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at,released_at)
    values (${q(claim)},${q(lecturer)},'2026-04-02T21:00:00Z','2026-04-02T21:45:00Z',null),
      (${q(claim)},${q(lecturer)},'2026-03-29T10:00:00Z','2026-03-29T18:00:00Z',now());`);
  await assignment({ currency: "CHF", amount: 80.90, from: "2026-04-01T09:00:00Z", until: "2026-04-01T10:00:00Z" });
  await assignment({ from: "2026-04-02T22:00:00Z", until: "2026-04-02T23:00:00Z" });
  await assignment({ status: "cancelled", from: "2026-04-01T12:00:00Z", until: "2026-04-01T13:00:00Z" });
  await assignment({ owner: other, from: "2026-04-01T09:00:00Z", until: "2026-04-01T10:00:00Z", gross: 999 });

  /** Record an isolated invoice with fictional attachment metadata. */
  async function invoice({ issued, amount, status, owner = lecturer, currency = "EUR" }) {
    const [id, document, version] = Array.from({ length: 3 },randomUUID);
    await sql(`insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values (${q(document)},${q(owner)},${q(owner)},'personal','invoice','Fictional invoice.pdf','application/pdf',100,'clean',${q(randomUUID())});
      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status)
      values (${q(version)},${q(document)},${q(owner)},${q(randomUUID())},1,${q(owner + "/" + version)},'Fictional invoice.pdf','application/pdf',100,${q("b".repeat(64))},'clean');
      insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,status,client_id)
      values (${q(id)},${q(owner)},${q(id)},${q(issued)},'2026-04-30',${q(currency)},${amount},${q(version)},${q(status)},${q(randomUUID())});`);
    return id;
  }

  /** Use the real payment ledger, including voided and period-boundary receipts. */
  async function pay(id, amount, time, { currency = "EUR", voided = false } = {}) {
    const payment = randomUUID();
    await sql(`insert into public.payment_records(id,invoice_id,amount,currency,paid_at,recorded_by,client_id,voided_at,voided_by)
      values (${q(payment)},${q(id)},${amount},${q(currency)},${q(time)},${q(admin)},${q(randomUUID())},
        ${voided ? `now(),${q(admin)}` : "null,null"});`);
    return payment;
  }

  const approved = await invoice({ issued: "2026-03-31", amount: 100, status: "approved" });
  const payment = await pay(approved,40,"2026-03-31T21:00:00Z");
  await pay(approved,10,"2026-04-02T22:00:00Z");
  await pay(approved,7,"2026-04-01T10:00:00Z",{ voided: true });
  const carryover = await invoice({ issued: "2026-03-20", amount: 20, status: "approved" });
  await pay(carryover,12,"2026-04-01T12:00:00Z");
  const settled = await invoice({ issued: "2026-04-01", amount: 18, status: "paid" });
  await pay(settled,18,"2026-04-01T12:00:00Z");
  await invoice({ issued: "2026-04-01", amount: 55, status: "rejected" });
  await invoice({ issued: "2026-04-01", amount: 58, status: "cancelled" });
  await invoice({ issued: "2026-04-02", amount: 80, status: "submitted", currency: "CHF" });
  const foreign = await invoice({ issued: "2026-04-01", amount: 140, status: "paid", owner: other });
  await pay(foreign,140,"2026-04-01T12:00:00Z");

  // A repayment is real negative cash on receipt day, independent of the
  // original invoice amount, and a voided repayment contributes nothing.
  await sql(`insert into private.invoice_series_corrections(id,claim_id,contract_id,contract_version,currency,reviewed_total,credited,credited_payment_ids,basis,due_on,note,proposed_by,client_id,responded_at,accepted)
    values (${q(correction)},${q(claim)},${q(contract)},1,'EUR',35,40,array[${q(payment)}::uuid],'{}','2026-04-30','Fictional accepted correction',${q(admin)},${q(randomUUID())},'2026-04-01T10:00Z',true);
    insert into private.invoice_series_repayments(correction_id,amount,received_on,reference,recorded_by,client_id,voided_at,voided_by,void_note)
    values (${q(correction)},3,'2026-04-02','Fictional repayment',${q(admin)},${q(randomUUID())},null,null,null),
      (${q(correction)},1,'2026-04-02','Fictional reversed repayment',${q(admin)},${q(randomUUID())},now(),${q(admin)},'Fictional void reason');`);

  const read = (who, expression) => actor(who, `select public.${expression}`, "aal1").then(JSON.parse);
  const accounts = (who, search = "") => read(who, `staff_lecturer_finance_accounts(${q(search)})`);
  const report = (who, from = "2026-03-29", until = "2026-04-02", id = lecturer) =>
    read(who, `staff_lecturer_finance_report(${q(id)},${q(from)},${q(until)})`);
  const courses = (who, from = "2026-03-29", until = "2026-04-02", id = lecturer, cursor) => {
    const after = cursor ? `,${q(cursor.at)},${q(cursor.claim_id)}` : "";
    return read(who, `staff_lecturer_finance_assignments(${q(id)},${q(from)},${q(until)}${after})`);
  };
  for (const who of [lecturer,other,customer]) {
    await assert.rejects(() => accounts(who), /42501/);
    await assert.rejects(() => report(who), /42501/);
    await assert.rejects(() => courses(who), /42501/);
  }
  await assert.rejects(() => accounts(admin,"x".repeat(101)), /22023/);
  await assert.rejects(() => report(admin,"2026-04-02","2026-04-01"), /22023/);
  await assert.rejects(() => report(admin,"2026-01-01","2028-01-02"), /22023/);
  await assert.rejects(() => report(admin,undefined,undefined,inactive), /22023/);
  await assert.rejects(() => report(admin,undefined,undefined,admin), /22023/);
  assert.equal((await accounts(manager)).length,50);
  assert.deepEqual(await accounts(admin,"  100% INStru  "),[{ id: lecturer,display_name: lecturerName }]);
  for (const expression of [
    `staff_lecturer_finance_accounts(${q(lecturerName)})`,
    `staff_lecturer_finance_report(${q(lecturer)},'2026-03-29','2026-04-02')`,
  ]) {
    for (const method of ["GET", "HEAD"]) {
      await assert.rejects(() => actor(admin, `set local request.method=${q(method)};
        select public.${expression}`), /PT405/);
    }
    await actor(admin, `set local request.method='POST'; select public.${expression}`);
  }

  const readMoney = (bucket, currency) => bucket.currencies.find((row) => row.currency === currency);
  const amounts = (bucket, currency) => {
    const row = readMoney(bucket,currency);
    return [row.confirmed_fee,row.invoiced,row.outstanding,row.paid].map(Number);
  };
  const summary = await report(admin);
  assert.deepEqual(summary.lecturer, { id: lecturer,display_name: lecturerName });
  assert.equal(summary.time_zone,"Europe/Berlin");
  assert.equal(summary.can_gross,true);
  assert.deepEqual(summary.months.map(({ month,assignments,sessions,teaching_minutes }) =>
    [month,assignments,sessions,teaching_minutes]), [["2026-03-01",1,1,180],["2026-04-01",1,2,135]]);
  const { totals, months } = summary;
  assert.deepEqual([totals.assignments,totals.sessions,totals.teaching_minutes],[2,3,315]);
  assert.deepEqual(totals.currencies.map(({ currency }) => currency),["CHF","EUR"]);
  assert.deepEqual(amounts(totals,"EUR"),[100.25,118,50,67]);
  assert.deepEqual(amounts(totals,"CHF"),[80.9,80,80,0]);
  assert.deepEqual(amounts(months[0],"EUR"),[100.25,100,50,40]);
  assert.deepEqual(amounts(months[1],"EUR"),[0,18,0,27]);
  assert.equal(readMoney(totals,"EUR").confirmed_fee,"100.25");
  assert.equal(readMoney(totals,"EUR").gross,"170.25");
  assert.equal(readMoney(totals,"EUR").platform,"70.00");
  assert.equal(readMoney(totals,"EUR").invoice_count,2);
  assert.equal(readMoney(totals,"CHF").missing_gross,1);
  assert.equal(readMoney(totals,"CHF").gross,null);

  const singleDay = await report(admin,"2026-04-02","2026-04-02");
  assert.equal(singleDay.totals.teaching_minutes,45);
  assert.deepEqual(amounts(singleDay.totals,"EUR"),[0,0,0,-3]);
  assert.deepEqual(amounts(singleDay.totals,"CHF"),[0,80,80,0]);

  // At both boundaries of a Berlin fallback day, adjacent allocations do not
  // count. The range-indexed read keeps the two actual clock hours inside it.
  for (const [from, until] of [
    ["2030-10-26T21:59:00Z","2030-10-26T22:00:00Z"],
    ["2030-10-27T00:30:00Z","2030-10-27T02:30:00Z"],
    ["2030-10-27T23:00:00Z","2030-10-27T23:01:00Z"],
  ]) {
    await assignment({ owner: other, from, until });
  }
  const fallbackDay = (await report(admin,"2030-10-27","2030-10-27",other)).totals;
  assert.deepEqual([fallbackDay.assignments, fallbackDay.sessions, fallbackDay.teaching_minutes],[1,1,120]);

  // The overlap view lists named courses that began before the filter.
  // Its agreement sum is independent of the legacy monthly fee attribution.
  const range = await courses(admin);
  assert.equal(range.summary.assignments,3);
  assert.equal(range.summary.completed,3);
  assert.equal(range.next_cursor,null);
  assert.deepEqual(range.items.map(({ title,currency,sessions }) => [title,currency,sessions]),[
    ["Overnight course","EUR",1], ["Cross-month course","EUR",2], ["Fictional assignment","CHF",1],
  ]);
  assert.equal(range.items[0].claim_id,dst);
  assert.equal(range.items[0].teaching_minutes,150);
  assert.equal(range.items[0].fee_in_period,false);
  assert.deepEqual(range.summary.currencies.map(({ currency,confirmed_fee,missing_gross }) =>
    [currency,confirmed_fee,missing_gross]),[["CHF","80.90",1],["EUR","175.25",1]]);
  const detail = (await courses(admin,"2026-04-02","2026-04-02")).items.find(({ claim_id }) => claim_id === claim);
  assert.equal(detail.title,"Cross-month course");
  assert.equal(detail.starts_at,"2026-03-31T21:30:00+00:00");
  assert.equal(detail.ends_at,"2026-04-02T21:45:00+00:00");
  assert.deepEqual([detail.sessions,detail.teaching_minutes,detail.fee_in_period],[1,45,false]);
  assert.deepEqual([detail.confirmed_fee,detail.gross,detail.platform],["100.25","170.25","70.00"]);
  const noCourses = await courses(admin,"2026-05-01","2026-05-01");
  assert.equal(noCourses.can_gross,true);
  assert.deepEqual(noCourses.items,[]);
  assert.deepEqual(noCourses.summary,{ assignments: 0, upcoming: 0, in_progress: 0, completed: 0, currencies: [] });
  await assert.rejects(() => read(admin,`staff_lecturer_finance_assignments(${q(lecturer)},'2026-04-02','2026-04-02',now(),null)`),/22023/);
  await assert.rejects(() => actor(admin,`set local request.method='GET';
    select public.staff_lecturer_finance_assignments(${q(lecturer)},'2026-04-02','2026-04-02')`),/PT405/);

  // A bounded first page carries the full summary; a second page only carries
  // its remaining items. Each claim contributes its agreement exactly once.
  await sql(`with fixtures as materialized (
      select gen_random_uuid() job_id,number from generate_series(1,62) number
    ), jobs as (
      insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
      select job_id,'Course '||number,'Fictional customer','online','filled',1,1,'EUR','fixed_total','Fictional accepted terms' from fixtures
      returning id
    ), claims as (
      insert into public.job_claims(job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)
      select id,${q(other)},gen_random_uuid(),1,1,'EUR','fixed_total','Fictional accepted terms',1 from jobs returning id,job_id
    )
    insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)
    select c.id,${q(other)},'2026-04-04T08:00:00Z'::timestamptz + make_interval(mins => f.number*5),
      '2026-04-04T08:00:00Z'::timestamptz + make_interval(mins => f.number*5+5)
    from claims c join fixtures f on f.job_id = c.job_id;`);
  const first = await courses(admin,"2026-04-04","2026-04-04",other);
  assert.equal(first.items.length,60);
  assert.equal(first.summary.assignments,62);
  assert.equal(first.summary.currencies[0].confirmed_fee,"62.00");
  assert.deepEqual(first.next_cursor,{ at: first.items.at(-1).starts_at, claim_id: first.items.at(-1).claim_id });
  const last = await courses(admin,"2026-04-04","2026-04-04",other,first.next_cursor);
  assert.deepEqual(last.items.map(({ title }) => title),["Course 61","Course 62"]);
  assert.deepEqual([last.next_cursor,last.summary],[null,null]);
  assert.equal(new Set([...first.items,...last.items].map(({ claim_id }) => claim_id)).size,62);

  // Deactivation or removal from the lecturer role cannot hide retained
  // invoice balances and confirmed staffing from authorised finance staff.
  const retained = await invoice({ issued: "2026-04-01", amount: 31.50, status: "approved", owner: inactive });
  await pay(retained,9.50,"2026-04-02T10:00:00Z");
  assert.deepEqual(await accounts(admin,"inactive instructor"),[{ id: inactive,display_name: "Fictional inactive instructor" }]);
  assert.deepEqual(amounts((await report(admin,undefined,undefined,inactive)).totals,"EUR"),[0,31.5,22,9.5]);
  await assert.rejects(() => report(inactive,undefined,undefined,inactive), /42501/);
  await sql(`delete from public.user_roles where user_id=${q(other)} and role='senior_lecturer'`);
  assert.deepEqual(await accounts(admin,"100X Instructor"),[{ id: other,display_name: "Fictional 100X Instructor" }]);
  assert.equal((await report(admin,undefined,undefined,other)).totals.assignments,1);

  const managerSummary = await report(manager);
  assert.equal(managerSummary.can_gross,false);
  for (const bucket of [managerSummary.totals,...managerSummary.months]) {
    for (const row of bucket.currencies) {
      assert.deepEqual([row.gross,row.platform,row.missing_gross],[null,null,null]);
    }
  }
  assert.deepEqual(amounts(managerSummary.totals,"EUR"),[100.25,118,50,67]);

  // Named course amounts and the monthly aggregate use the same accepted split.
  const amendment = randomUUID();
  const original = q('{"amount":100.25,"total_amount":100.25,"currency":"EUR","rate_unit":"fixed_total"}');
  const accepted = q('{"amount":124.50,"total_amount":124.50,"currency":"EUR","rate_unit":"fixed_total"}');
  await sql(`set request.jwt.claims=${q(JSON.stringify({ sub: admin, role: "authenticated", aal: "aal1" }))};
    insert into private.assignment_change_requests(id,claim_id,requester_id,lecturer_id,reason,status,original,proposed,source_hash)
    values (${q(amendment)},${q(claim)},${q(admin)},${q(lecturer)},'Fictional consented amendment','applied',
      ${original},${accepted},'fixture');
    insert into private.assignment_amendments(claim_id,change_id,version,original,accepted,manager_id,lecturer_id)
    values (${q(claim)},${q(amendment)},1,${original},${accepted},${q(admin)},${q(lecturer)});`);
  const amendedReport = await courses(admin,"2026-04-02","2026-04-02");
  const amended = amendedReport.items.find(({ claim_id }) => claim_id === claim);
  const amendedDetails = [amended.confirmed_fee,amended.gross,amended.platform];
  const commissionAmounts = await actor(admin,`select jsonb_build_array(lecturer_net_total_amount::text,
    gross_total_amount::text,platform_total_amount::text) from public.commission_report(null) where claim_id=${q(claim)};`).then(JSON.parse);
  assert.deepEqual(amendedDetails,["124.50","170.25","45.75"]);
  assert.deepEqual(amendedDetails,commissionAmounts);
  const amendedMonthly = readMoney((await report(admin)).totals, "EUR");
  assert.deepEqual([amendedMonthly.confirmed_fee, amendedMonthly.gross, amendedMonthly.platform],
    ["124.50", "170.25", "45.75"]);
  const dashboardRows = await actor(admin, `select coalesce(jsonb_agg(row order by currency),'[]')
    from public.dashboard_financial_summary() row`).then(JSON.parse);
  assert.deepEqual(dashboardRows.map(({ currency, amount, accepted_gross }) =>
    [currency, amount, accepted_gross]), [["CHF",0,0],["EUR",944.50,1169.25]]);
  const commissionByJob = (job) => actor(admin, `select coalesce(jsonb_agg(row order by claim_id),'[]') from public.job_commission_report(${q(job)}) row`).then(JSON.parse);
  const [amendedPrice] = await commissionByJob(amended.job_id);
  assert.deepEqual([amendedPrice.lecturer_net_total_amount, amendedPrice.gross_total_amount, amendedPrice.platform_total_amount], amendedDetails.map(Number));
  const legacyJob = await sql(`select job_id from public.job_claims where id=${q(dst)}`);
  const [legacyPrice] = await commissionByJob(legacyJob);
  assert.deepEqual([legacyPrice.claim_id,legacyPrice.lecturer_net_total_amount,legacyPrice.gross_total_amount,legacyPrice.platform_total_amount,legacyPrice.pricing_model], [dst,75,null,null,"legacy_net"]);
  assert.equal(readMoney(amendedReport.summary,"EUR").platform,"45.75");
  assert.equal(await sql(`select total_amount from public.job_claims where id=${q(claim)}`),"100.25");

  await sql("delete from public.role_permissions where role='management' and permission='jobs.manage'");
  const managerCourses = await courses(manager);
  assert.equal(managerCourses.can_gross,false);
  for (const item of managerCourses.items) {
    assert.deepEqual([item.job_id,item.gross,item.platform],[null,null,null]);
    assert.ok(item.title);
  }
  for (const row of managerCourses.summary.currencies) {
    assert.deepEqual([row.gross,row.platform,row.missing_gross],[null,null,null]);
  }
  if (process.env.PORTAL_INVOICE_HTTP_PROBE) {
    const { compareStaff } = await import("./testing/staff-http-fixture.mjs");
    await compareStaff({database,sql,admin,manager,lecturer,other,accounts,report,courses,first,last});
  }
  await sql("delete from public.role_permissions where role='management' and permission='finance.manage'");
  await assert.rejects(() => accounts(manager), /42501/);
  await assert.rejects(() => report(manager), /42501/);
  await assert.rejects(() => courses(manager), /42501/);
  await sql(`update public.profiles set active=false where id=${q(admin)}`);
  await assert.rejects(() => accounts(admin), /42501/);
  await assert.rejects(() => report(admin), /42501/);
  assert.equal(await sql(`select has_function_privilege('anon','public.staff_lecturer_finance_report(uuid,date,date)','EXECUTE')
    or has_function_privilege('service_role','public.staff_lecturer_finance_accounts(text)','EXECUTE')
    or has_function_privilege('anon','public.staff_lecturer_finance_assignments(uuid,date,date,timestamptz,uuid)','EXECUTE')
    or has_function_privilege('service_role','public.staff_lecturer_finance_assignments(uuid,date,date,timestamptz,uuid)','EXECUTE')`),"f");

  console.log("PASS Individual lecturer finance authority, original currency, effective dates, exact fees, invoices and net cash.");
});
