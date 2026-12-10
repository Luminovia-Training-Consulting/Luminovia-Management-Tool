/** Exercise scoped company intake, frozen documents and actual ledger approval independently of hosted data. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("company_invoice_intake", async ({ sql, actor }) => {
  const [teacher, company, colleague, foreign, manager, admin, unrelated] =
    Array.from({ length: 7 }, randomUUID);
  const [organisation, other] = Array.from({ length: 2 }, randomUUID);
  const roles = [
    [teacher, "lecturer"],
    [company, "client"],
    [colleague, "client"],
    [foreign, "client"],
    [manager, "management"],
    [admin, "admin"],
    [unrelated, "lecturer"],
  ];
  await sql(`
    insert into auth.users(id,email) values ${roles.map(([id]) => `(${q(id)},${q(id + "@invoice-intake.invalid")})`).join(",")};
    insert into public.user_roles(user_id,role) values ${roles.map(([id, role]) => `(${q(id)},${q(role)})`).join(",")};
    insert into public.organisations(id,name) values (${q(organisation)},'Fixture invoice company'),(${q(other)},'Fixture unrelated company');
    insert into public.client_organisation_memberships(user_id,organisation_id)
    values (${q(company)},${q(organisation)}),(${q(colleague)},${q(organisation)}),(${q(foreign)},${q(other)});
  `);
  const json = (value) => `${q(JSON.stringify(value))}::jsonb`;
  const rpc = async (who, name, args = []) =>
    JSON.parse(await actor(who, `select public.${name}(${args.join(",")})`));
  const invoiceCount = () =>
    sql("select count(*) from private.accounting_customer_invoices");
  const hasPDF = (who, id) =>
    actor(
      who,
      `select count(*) from public.document_versions where id=${q(id)}`,
    );
  async function pdf(owner, clean = true) {
    const [id, version, key] = Array.from({ length: 3 }, randomUUID);
    const status = clean ? "clean" : "quarantined";
    await sql(`
      insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values (${q(id)},${q(owner)},${q(owner)},'personal','material','Fictional PDF','application/pdf',100,${q(status)},${q(key)});
      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status)
      values (${q(version)},${q(id)},${q(owner)},${q(key)},1,${q(owner + "/" + version)},'Fictional PDF','application/pdf',100,${q("b".repeat(64))},${q(status)});
      update public.documents set current_version_id=${q(version)} where id=${q(id)};
    `);
    return { id, version };
  }
  async function agreement(org = organisation, currency = "EUR") {
    const [id, job] = Array.from({ length: 2 }, randomUUID);
    await sql(`
      insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
      values (${q(job)},'Fixture teaching agreement','Fixture invoice company','online','filled',100.01,100.01,${q(currency)},'fixed_total','Accepted terms');
      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)
      values (${q(id)},${q(job)},${q(teacher)},${q(randomUUID())},100.01,100.01,${q(currency)},'fixed_total','Accepted terms',1);
      insert into private.claim_revenue_ledger(claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency)
      values (${q(id)},${q(job)},${q(org)},${q(teacher)},200.03,200.03,50,100.02,100.01,100.01,${q(currency)});
    `);
    return id;
  }
  const file = await pdf(company);
  const otherFile = await pdf(foreign);
  const unclean = await pdf(company, false);
  const agreementId = await agreement();
  const secondAgreement = await agreement();
  const foreignAgreement = await agreement(other);
  const candidate = {
    claim_ids: [agreementId],
    number: "FICTIONAL-001",
    issued_on: "2001-01-01",
    due_on: "2001-02-01",
    currency: "EUR",
    total_amount: "200.03",
    document_version_id: file.version,
    difference_reason: "",
  };
  const submit = (
    payload = candidate,
    key = randomUUID(),
    who = company,
    org = organisation,
  ) =>
    rpc(who, "submit_company_invoice_intake", [q(org), q(key), json(payload)]);
  const review = (
    id,
    version = 1,
    action = "approve",
    reason = "",
    key = randomUUID(),
    who = manager,
  ) =>
    rpc(who, "review_company_invoice_intake", [
      q(id),
      String(version),
      q(action),
      q(reason),
      q(key),
    ]);
  const list = (who, org = null, status = null) =>
    rpc(who, "company_invoice_intakes", [
      org ? q(org) : "null",
      status ? q(status) : "null",
    ]);
  const candidates = (who, org = organisation) =>
    rpc(who, "company_invoice_intake_candidates", [q(org)]);

  assert.deepEqual(
    new Set((await candidates(company)).map((row) => row.claim_id)),
    new Set([agreementId, secondAgreement]),
  );
  assert.ok(
    (await candidates(company)).every(
      (row) => row.accepted_charge === "200.03",
    ),
  );
  await assert.rejects(candidates(foreign), /42501/);
  await assert.rejects(candidates(manager), /42501/);
  await assert.rejects(list(company), /42501/);
  await assert.rejects(
    submit({ ...candidate, claim_ids: [foreignAgreement] }),
    /42501/,
  );
  await assert.rejects(
    submit({ ...candidate, document_version_id: otherFile.version }),
    /42501/,
  );
  await assert.rejects(
    submit({ ...candidate, document_version_id: unclean.version }),
    /42501/,
  );
  await assert.rejects(submit({ ...candidate, currency: "CHF" }), /42501/);
  await assert.rejects(
    submit({ ...candidate, number: "", total_amount: "200.030" }),
    /22023/,
  );
  assert.equal(await invoiceCount(), "0");
  console.log(
    "PASS Company intake candidates and submitted evidence stay tenant and original-currency scoped",
  );

  const submissionKey = randomUUID();
  const submitted = await submit(candidate, submissionKey);
  assert.equal(submitted.status, "pending");
  assert.equal(submitted.accepted_amount, "200.03");
  assert.equal(submitted.agreements[0].claim_id, agreementId);
  assert.equal(submitted.agreements[0].accepted_charge, "200.03");
  assert.equal(submitted.pdf_name, "Fictional PDF");
  assert.equal(submitted.document_id, file.id);
  assert.deepEqual(await submit(candidate, submissionKey), submitted);
  await assert.rejects(
    submit({ ...candidate, number: "FICTIONAL-CONFLICT" }, submissionKey),
    /PT409/,
  );
  await assert.rejects(submit(candidate), /PT409/);
  assert.equal(await invoiceCount(), "0");
  assert.equal(await hasPDF(company, file.version), "1");
  assert.equal(await hasPDF(manager, file.version), "1");
  assert.equal(await hasPDF(foreign, file.version), "0");
  assert.equal(await hasPDF(unrelated, file.version), "0");
  assert.equal((await list(colleague, organisation))[0].id, submitted.id);
  await assert.rejects(list(foreign, organisation), /42501/);
  assert.deepEqual(await list(foreign, other), []);
  await assert.rejects(
    sql(
      `update public.documents set original_name='changed' where id=${q(file.id)}`,
    ),
    /23514/,
  );
  await assert.rejects(
    sql(`delete from public.document_versions where id=${q(file.version)}`),
    /23514/,
  );
  const preview = JSON.parse(
    await sql(`select private.deletion_snapshot('document',${q(file.id)})`),
  );
  assert.ok(
    preview.blockers.some(
      ({ kind }) => kind === "private.company_invoice_intakes",
    ),
  );
  const adminFile = await pdf(admin);
  await assert.rejects(
    rpc(admin, "register_customer_invoice", [
      json({ ...candidate, document_version_id: adminFile.version }),
      q(randomUUID()),
    ]),
    /PT409/,
  );
  console.log(
    "PASS Pending intake is retryable, reserves the accepted claim, and freezes exactly the associated PDF",
  );

  const managementAccess = await rpc(manager, "accounting_access");
  assert.equal(managementAccess.can_review_company_invoice_intakes, true);
  assert.equal(managementAccess.can_manage_customer_invoices, false);
  await assert.rejects(
    rpc(manager, "register_customer_invoice", [
      json(candidate),
      q(randomUUID()),
    ]),
    /42501/,
  );
  await assert.rejects(
    review(submitted.id, 1, "approve", "", randomUUID(), company),
    /42501/,
  );
  await assert.rejects(review(submitted.id, 2), /PT409/);
  const approvalKey = randomUUID();
  const approved = await review(submitted.id, 1, "approve", "", approvalKey);
  assert.equal(approved.status, "approved");
  assert.equal(approved.version, 2);
  assert.deepEqual(approved.agreements, submitted.agreements);
  assert.deepEqual(
    await review(submitted.id, 1, "approve", "", approvalKey),
    approved,
  );
  await assert.rejects(
    review(submitted.id, 1, "approve", "", randomUUID(), admin),
    /PT409/,
  );
  assert.equal(await invoiceCount(), "1");
  assert.equal(
    await sql(
      `select total_amount::text from private.accounting_customer_invoices where id=${q(approved.invoice_id)}`,
    ),
    "200.03",
  );
  assert.equal(
    await sql(`select kind from public.documents where id=${q(file.id)}`),
    "invoice",
  );
  assert.equal(
    await sql(
      `select gross_total_amount::text from private.claim_revenue_ledger where claim_id=${q(agreementId)}`,
    ),
    "200.03",
  );
  assert.equal(await hasPDF(manager, file.version), "1");
  await sql(
    `update public.client_organisation_memberships set removed_at=now() where user_id=${q(company)} and organisation_id=${q(organisation)}`,
  );
  await assert.rejects(list(company, organisation), /42501/);
  assert.equal(await hasPDF(company, file.version), "0");
  console.log(
    "PASS Only current Management can approve an exact version once without broad gross finance permission",
  );

  const forRejection = await pdf(colleague);
  const rejectInput = {
    ...candidate,
    claim_ids: [secondAgreement],
    number: "FICTIONAL-002",
    total_amount: "199.99",
    document_version_id: forRejection.version,
  };
  const reviewCase = await submit(rejectInput, randomUUID(), colleague);
  await assert.rejects(review(reviewCase.id), /22023/);
  await assert.rejects(review(reviewCase.id, 1, "reject", "x"), /22023/);
  const rejectKey = randomUUID();
  const rejected = await review(
    reviewCase.id,
    1,
    "reject",
    "Fictional evidence differs",
    rejectKey,
  );
  assert.equal(rejected.status, "rejected");
  assert.equal(rejected.document_id, null);
  assert.equal(rejected.document_version_id, null);
  assert.deepEqual(
    await review(
      reviewCase.id,
      1,
      "reject",
      "Fictional evidence differs",
      rejectKey,
    ),
    rejected,
  );
  assert.equal(await hasPDF(manager, forRejection.version), "0");
  assert.equal(await hasPDF(colleague, forRejection.version), "1");
  assert.equal(await invoiceCount(), "1");
  assert.ok(
    (await candidates(colleague)).some(
      ({ claim_id }) => claim_id === secondAgreement,
    ),
  );
  assert.equal(
    await sql(
      "select count(*) from public.audit_events where action='accounting.company_invoice_rejected'",
    ),
    "1",
  );
  const activity = await rpc(manager, "admin_audit_events", [
    "null",
    "null",
    q("accounting.company_invoice_rejected"),
  ]);
  assert.equal(activity.items[0].resource_id, reviewCase.id);
  assert.ok(!JSON.stringify(activity.items).includes(rejectInput.number));
  assert.ok(
    !JSON.stringify(activity.items).includes("Fictional evidence differs"),
  );
  assert.equal(
    await sql(
      "select has_function_privilege('authenticated','private.register_customer_invoice_for_intake(jsonb,uuid,uuid)','execute')",
    ),
    "f",
  );
  console.log(
    "PASS Rejection requires a reason, releases the claim and PDF, and records no financial effect",
  );

  const concurrentCase = await submit(
    { ...rejectInput, total_amount: "200.03" },
    randomUUID(),
    colleague,
  );
  const decisions = await Promise.allSettled([
    review(concurrentCase.id),
    review(concurrentCase.id, 1, "approve", "", randomUUID(), admin),
  ]);
  assert.equal(
    decisions.filter(({ status }) => status === "fulfilled").length,
    1,
  );
  assert.match(
    String(decisions.find(({ status }) => status === "rejected").reason),
    /PT409/,
  );
  assert.equal(await invoiceCount(), "2");
  console.log(
    "PASS Concurrent independent reviewers cannot record the same intake twice",
  );

  // Use tied timestamps across the page boundary and a large older history
  // to verify that the cursor never skips or repeats an invoice.
  await sql(`insert into private.company_invoice_intakes (
      organisation_id,submitted_by,submission_key,submission_fingerprint,number,issued_on,due_on,
      currency,total_amount,accepted_amount,difference_reason,status,submitted_at,reviewed_at)
    select organisation,${q(company)},gen_random_uuid(),'fixture','Fictional history '||entry,
        '2000-01-01','2000-01-31','EUR',200.03,200.03,'','rejected','2000-01-02T00:00:00Z','2000-01-03T00:00:00Z'
    from (values (${q(organisation)}::uuid),(${q(other)}::uuid)) tenant(organisation)
    cross join generate_series(1,121) entry;`);
  const page = (who, scope, status, cursor = null) => rpc(who, "company_invoice_intakes", [
    scope ? q(scope) : "null", status ? q(status) : "null",
    cursor ? q(cursor.submitted_at) : "null", cursor ? q(cursor.id) : "null",
  ]);
  const legacy = await rpc(colleague, "company_invoice_intakes", [q(organisation), q("rejected")]);
  assert.equal(legacy.length, 100);
  const fetched = [];
  let cursor = null;
  do {
    const batch = await page(colleague, organisation, "rejected", cursor);
    assert.ok(batch.items.length <= 25);
    assert.ok(batch.items.every((item) => item.organisation_id === organisation && item.status === "rejected"));
    fetched.push(...batch.items);
    cursor = batch.next_cursor;
  } while (cursor);
  assert.equal(fetched.filter((item) => item.number.startsWith("Fictional history ")).length, 121);
  assert.equal(new Set(fetched.map(({ id }) => id)).size, fetched.length);
  assert.deepEqual(fetched.slice(0, 100), legacy);
  const reviewerPage = await page(manager, null, "rejected");
  assert.equal(reviewerPage.items.length, 25);
  await assert.rejects(page(foreign, organisation, "rejected", reviewerPage.next_cursor), /42501/);
  await assert.rejects(page(company, organisation, "rejected", reviewerPage.next_cursor), /42501/);
  await assert.rejects(page(colleague, null, "rejected"), /42501/);
  await assert.rejects(rpc(manager, "company_invoice_intakes", ["null", "null", "null", q(randomUUID())]), /22023/);
  console.log("PASS Cursor pages retain legacy order and current company and review scope beyond 100 tied rows");
});
