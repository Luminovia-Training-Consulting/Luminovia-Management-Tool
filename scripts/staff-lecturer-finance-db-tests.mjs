/** Prove individual finance projections, local date boundaries and access in fictional PostgreSQL fixtures. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("staff_lecturer_finance", async ({ sql, actor }) => {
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
    from, until, status = "confirmed", gross }) {
    const [job, claim] = [randomUUID(),randomUUID()];
    await sql(`insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
      values (${q(job)},'Fictional assignment','Fictional customer','online','filled',${amount},${amount},${q(currency)},'fixed_total','Fictional accepted terms');
      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,amount,total_amount,currency,rate_unit,terms,terms_version)
      values (${q(claim)},${q(job)},${q(owner)},${q(randomUUID())},${q(status)},${amount},${amount},${q(currency)},'fixed_total','Fictional accepted terms',1);
      insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)
      values (${q(claim)},${q(owner)},${q(from)},${q(until)});`);
    if (gross !== undefined) {
      await sql(`insert into private.claim_revenue_ledger(claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency)
        values (${q(claim)},${q(job)},${q(organisation)},${q(owner)},${gross},${gross},50,${gross-amount},${amount},${amount},${q(currency)});`);
    }
    return claim;
  }

  // Berlin jumps from UTC+1 to UTC+2 during the first block; March and April
  // split the next session at midnight without counting its fee twice.
  await assignment({ from: "2026-03-28T22:30:00Z", until: "2026-03-29T01:30:00Z", amount: 75 });
  const claim = await assignment({ from: "2026-03-31T21:30:00Z", until: "2026-03-31T22:30:00Z", gross: 170.25 });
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
  for (const who of [lecturer,other,customer]) {
    await assert.rejects(() => accounts(who), /42501/);
    await assert.rejects(() => report(who), /42501/);
  }
  await assert.rejects(() => accounts(admin,"x".repeat(101)), /22023/);
  await assert.rejects(() => report(admin,"2026-04-02","2026-04-01"), /22023/);
  await assert.rejects(() => report(admin,"2026-01-01","2028-01-02"), /22023/);
  await assert.rejects(() => report(admin,undefined,undefined,inactive), /22023/);
  await assert.rejects(() => report(admin,undefined,undefined,admin), /22023/);
  assert.equal((await accounts(manager)).length,50);
  assert.deepEqual(await accounts(admin,"  100% INStru  "),[{ id: lecturer,display_name: lecturerName }]);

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
  await sql("delete from public.role_permissions where role='management' and permission='finance.manage'");
  await assert.rejects(() => accounts(manager), /42501/);
  await assert.rejects(() => report(manager), /42501/);
  await sql(`update public.profiles set active=false where id=${q(admin)}`);
  await assert.rejects(() => accounts(admin), /42501/);
  await assert.rejects(() => report(admin), /42501/);
  assert.equal(await sql(`select has_function_privilege('anon','public.staff_lecturer_finance_report(uuid,date,date)','EXECUTE')
    or has_function_privilege('service_role','public.staff_lecturer_finance_accounts(text)','EXECUTE')`),"f");

  console.log("PASS Individual lecturer finance authority, original currency, effective dates, exact fees, invoices and net cash.");
});
