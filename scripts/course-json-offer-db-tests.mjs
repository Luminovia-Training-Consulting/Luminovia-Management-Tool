import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";
import { takeoverCompanyFixture, takeoverLecturerFixtures } from "./testing/takeover-fixtures.mjs";

await withTestDatabase("course_json_offers", async ({ sql, actor }) => {
  const [admin, manager, lecturer, duplicate, company, customTopic, contact, otherCompany, archivedCompany] = Array.from(
    { length: 9 },
    randomUUID,
  );
  const roles = [
    [admin, "admin"],
    [manager, "management"],
    [lecturer, "lecturer"],
    [duplicate, "lecturer"],
    [contact, "client"],
  ];
  const instructor = "Fictional JSON Instructor";
  await sql(`
    insert into auth.users(id,email,email_confirmed_at) values
      ${roles.map(([id]) => `(${q(id)},${q(id + "@example.invalid")},now())`).join(",")};
    insert into public.user_roles(user_id,role) values
      ${roles.map(([id, role]) => `(${q(id)},${q(role)})`).join(",")};
    update public.profiles set display_name = ${q(instructor)} where id = ${q(lecturer)};
    insert into public.organisations(id,name,archived_at) values
      (${q(company)},'Fictional JSON company',null),
      (${q(otherCompany)},'Other fictional JSON company',null),
      (${q(archivedCompany)},'Archived fictional JSON company',now());
    insert into public.client_organisation_memberships(user_id,organisation_id)
      values (${q(contact)},${q(company)});
    insert into public.topics(id,kind,label_de,label_en)
      values (${q(customTopic)},'topic','JSON-Fachthema','JSON subject');
    insert into private.compensation_policy(singleton,version,regular_percent,senior_percent,updated_by)
      values (true,1,55,65,${q(admin)})
      on conflict (singleton) do update set regular_percent=55,senior_percent=65;
  `);
  await takeoverLecturerFixtures(sql, [lecturer]);

  const currency = "CHF";
  const terms = "Fictional revised order terms.";
  const requiredTopic = {
    kind: "topic",
    label_de: "JSON-Fachthema",
    label_en: "JSON subject",
  };
  const coursePackage = (month, offer = {}) => ({
    format: "luminovia.course",
    version: 1,
    course: {
      title: "Fictional portable course",
      description: "Shared course description",
    },
    run: {
      time_zone: "Europe/Berlin",
      delivery_type: "online",
      sessions: [
        {
          starts_at: `2064-${month}-01T10:00:00+01:00`,
          ends_at: `2064-${month}-01T12:00:00+01:00`,
        },
      ],
    },
    offer: {
      linked_course: false,
      audience: "marketplace",
      terms,
      requires_contract: false,
      claim_deadline: "2063-12-01T10:00:00+01:00",
      pricing: {
        basis: "net",
        amount: 125,
        total_amount: 250,
        currency,
        rate_unit: "per_hour",
      },
      ...offer,
    },
  });
  const rpc = (who, query) =>
    actor(who, `select to_jsonb(public.${query})`, "aal2").then(JSON.parse);
  const load = (value, { publish = false, who = admin, request = randomUUID() } = {}) =>
    rpc(who, `import_course_json(${q(request)},${q(company)},${q(JSON.stringify(value))}::jsonb,${publish})`);
  const loadBatch = (value, request) =>
    rpc(admin, `import_course_json_batch_item(${q(request)},${q(company)},${q(JSON.stringify(value))}::jsonb,false,false)`);
  const previous = coursePackage("12");
  previous.course.title = "Fictional removed import";
  const previousRequest = randomUUID();
  await sql(`insert into private.course_json_import_receipts(actor_id,request_id,request_digest,job_id,published)
    values (${q(admin)},${q(previousRequest)},extensions.digest(convert_to(jsonb_build_array(
      ${q(company)}::uuid,false,${q(JSON.stringify(previous))}::jsonb)::text,'UTF8'),'sha256'),${q(randomUUID())},false)`);
  await assert.rejects(loadBatch(previous, previousRequest), /PT410: course_json_targets_removed/);
  await assert.rejects(loadBatch({ ...previous, organisation_name: "Different source" }, previousRequest), /PT409/);
  const recoveryRequest = randomUUID();
  const recovered = await loadBatch(previous, recoveryRequest);
  assert(recovered.job_id);
  assert.deepEqual(await loadBatch(previous, recoveryRequest), recovered);
  await assert.rejects(loadBatch(previous, randomUUID()), /PT409: course_json_existing_match/);

  const dump = (job, { assignee = false, who = admin } = {}) =>
    rpc(who, `course_json_export(null,null,${q(job)},false,false,${assignee})`);
  const state = (job) =>
    sql(`select status from public.jobs where id=${q(job)}`);
  const financeCourses = (from, until) =>
    rpc(admin, `staff_lecturer_finance_assignments(${q(lecturer)},${q(from)},${q(until)})`);

  const draft = await load(coursePackage("01", { publication: "published" }));
  assert.equal(await state(draft.job_id), "draft");
  assert.equal(
    await sql(`select count(*) from public.notifications where resource_id=${q(draft.job_id)}`),
    "0",
  );
  const standalone = await dump(draft.job_id);
  assert.equal(standalone.offer.linked_course, false);
  assert.equal(standalone.offer.title, "Fictional portable course");
  assert.equal(standalone.offer.description, "Shared course description");
  assert.equal(standalone.offer.publication, "draft");
  assert.equal(standalone.offer.terms, terms);
  assert.equal(new Date(standalone.offer.claim_deadline).toISOString(), "2063-12-01T09:00:00.000Z");
  await assert.rejects(load(coursePackage("01", { claim_deadline: "tomorrow" })), /course_json_offer_deadline_invalid/);
  assert.deepEqual(standalone.offer.pricing, coursePackage("01").offer.pricing);
  const published = await load(standalone, { publish: true });
  assert.equal(await state(published.job_id), "published");
  assert.equal((await dump(published.job_id)).offer.publication, "published");

  // The creator of an ordinary legacy net offer may have different finance
  // authority than the administrator transferring it to a new course.
  const linkedNetPackage = coursePackage("08", { linked_course: true });
  const linkedNet = await load(linkedNetPackage, { who: manager });
  const exportedNet = await dump(linkedNet.job_id, { who: manager });
  assert.equal(exportedNet.offer.linked_course, true);
  assert.deepEqual(exportedNet.offer.pricing, linkedNetPackage.offer.pricing);
  const importedNet = await load(exportedNet);
  assert.equal(await state(importedNet.job_id), "draft");
  assert.deepEqual(
    (await dump(importedNet.job_id)).offer.pricing,
    exportedNet.offer.pricing,
  );
  assert.equal(
    await sql(
      `select count(*) from private.job_commission_offers where job_id=${q(importedNet.job_id)}`,
    ),
    "0",
  );
  assert.equal(
    await sql(
      `select count(*) from private.client_course_requests where job_id=${q(importedNet.job_id)}`,
    ),
    "0",
  );
  await assert.rejects(
    () =>
      load({
        ...exportedNet,
        offer: {
          ...exportedNet.offer,
          pricing: { ...exportedNet.offer.pricing, platform_percent: 50 },
        },
      }),
    /22023/,
  );

  // The normal form and its API still require gross pricing for this caller.
  const unpublished = await load({ ...linkedNetPackage, offer: undefined });
  const interactive = await rpc(
    admin,
    `course_run_job_defaults(${q(unpublished.course_run_id)})`,
  );
  const netForm = {
    source_revision: interactive.source_revision,
    amount: 125,
    total_amount: 250,
    currency,
    rate_unit: "per_hour",
    status: "draft",
    terms,
  };
  await assert.rejects(
    () =>
      rpc(
        admin,
        `create_course_run_job(${q(unpublished.course_run_id)},${q(JSON.stringify(netForm))}::jsonb,null,${q(randomUUID())})`,
      ),
    /Use full customer fee for commission offers/,
  );

  const paid = coursePackage("02", {
    linked_course: true,
    title: "Fictional job-specific title",
    terms: "Fictional custom terms.".padEnd(11995, "x") + " done",
    topics: [requiredTopic],
    pricing: {
      basis: "gross",
      amount: 400,
      total_amount: 800,
      currency,
      rate_unit: "per_hour",
      platform_percent: 36.5,
    },
  });
  const linkedRequest = randomUUID();
  const linked = await load(paid, { request: linkedRequest });
  assert.deepEqual(await load(paid, { request: linkedRequest }), linked);
  const linkedFile = await dump(linked.job_id);
  assert.equal(linkedFile.offer.linked_course, true);
  assert.equal(linkedFile.offer.title, paid.offer.title);
  assert.equal(linkedFile.offer.terms, paid.offer.terms);
  assert.deepEqual(linkedFile.offer.pricing, paid.offer.pricing);
  assert.deepEqual(linkedFile.offer.topics, [requiredTopic]);
  assert.deepEqual(linkedFile.course.topics ?? [], []);
  await assert.rejects(dump(linked.job_id, { who: manager }), /42501/);
  await sql(`
    insert into public.course_sessions(course_run_id,starts_at,ends_at)
    values (${q(linked.course_run_id)},'2064-02-02T09:00:00Z','2064-02-02T11:00:00Z');
  `);
  await assert.rejects(dump(linked.job_id), /course_json_offer_split_schedule_unsupported/);

  const staffed = coursePackage("03", { assignee: { display_name: instructor } });
  await assert.rejects(load(staffed), /course_json_assignee_publication_required/);
  const staffedRequest = randomUUID();
  const assignment = await load(staffed, { publish: true, request: staffedRequest });
  assert.equal(await state(assignment.job_id), "filled");
  assert.deepEqual(await load(staffed, { publish: true, request: staffedRequest }), assignment);
  assert.deepEqual(
    (await dump(assignment.job_id, { assignee: true })).offer.assignee,
    { display_name: instructor },
  );
  assert.equal((await dump(assignment.job_id)).offer.assignee, undefined);
  assert.equal(
    await sql(`select count(*) from public.job_claims where job_id=${q(assignment.job_id)} and lecturer_id=${q(lecturer)} and status='confirmed'`),
    "1",
  );
  // Publication with a named lecturer commits a real manual claim, which
  // appears with its agreed original-currency compensation in staff finance.
  const [futureFinanceCourse] = (await financeCourses("2064-03-01", "2064-03-01")).items;
  assert.equal(futureFinanceCourse.job_id,assignment.job_id);
  assert.equal(futureFinanceCourse.title,staffed.course.title);
  assert.deepEqual([futureFinanceCourse.state,futureFinanceCourse.currency,futureFinanceCourse.confirmed_fee],
    ["upcoming","CHF","250.00"]);
  const verifiedJobCount = await sql("select count(*) from public.jobs");
  await assert.rejects(load(staffed, { publish: true }), /course_json_assignee_ineligible/);
  assert.equal(await sql("select count(*) from public.jobs"), verifiedJobCount);
  await sql(`update public.profiles set display_name = ${q(instructor)} where id = ${q(duplicate)}`);
  await assert.rejects(
    load(coursePackage("04", { assignee: { display_name: instructor } }), { publish: true }),
    /course_json_assignee_unresolved/,
  );
  assert.equal(await sql("select count(*) from public.jobs"), verifiedJobCount);

  const unavailable = coursePackage("05", { assignee: { display_name: "Unregistered lecturer" } });
  await assert.rejects(load(unavailable, { publish: true }), /course_json_assignee_unresolved/);
  assert.equal(await sql("select count(*) from public.jobs"), verifiedJobCount);

  const grossStandalone = await load(
    coursePackage("06", { pricing: paid.offer.pricing }),
  );
  assert.equal(await state(grossStandalone.job_id), "draft");
  assert.equal(
    await sql(`select count(*) from public.notifications where resource_id=${q(grossStandalone.job_id)}`),
    "0",
  );
  const grossStandaloneFile = await dump(grossStandalone.job_id);
  assert.equal(grossStandaloneFile.offer.linked_course, false);
  assert.deepEqual(grossStandaloneFile.offer.pricing, paid.offer.pricing);

  await sql(`insert into private.company_lecturers(organisation_id,lecturer_id) values(${q(company)},${q(lecturer)})`);
  const internal = await load(
    coursePackage("07", { linked_course: true, audience: "company", pricing: null }),
    { publish: true },
  );
  assert.equal(await state(internal.job_id), "published");
  const internalFile = await dump(internal.job_id);
  assert.equal(internalFile.offer.audience, "company");
  assert.equal(internalFile.offer.pricing ?? null, null);
  assert.equal(
    await sql(`select count(*) from private.job_commission_offers where job_id=${q(internal.job_id)}`),
    "0",
  );
  // Named internal packages confirm staffing without publishing a priced marketplace offer.
  await sql(`update public.profiles set display_name = 'Fictional second teacher' where id = ${q(duplicate)}`);
  const internalStaffingPackage = coursePackage("08", {
    linked_course: true,
    audience: "company",
    pricing: null,
    assignee: { display_name: instructor },
  });
  const internalStaffed = await load(internalStaffingPackage, { publish: true });
  assert.equal(await state(internalStaffed.job_id), "filled");
  assert.equal(
    await sql(`select count(*) from public.job_claims claim join public.jobs job on job.id=claim.job_id
      where claim.job_id=${q(internalStaffed.job_id)} and claim.lecturer_id=${q(lecturer)}
      and claim.status='confirmed' and job.company_internal`),
    "1",
  );
  // Recorded staffing has no claim on the marketplace or on billing.
  const recorded = coursePackage("09", {
    linked_course: true,
    audience: "company",
    publication: "recorded",
    terms: "Fiktiver bereits organisierter Unterricht. Kalendersatz 45 EUR je Stunde.",
    assignee: { display_name: instructor },
    claim_deadline: undefined,
    requires_contract: undefined,
    pricing: undefined,
  });
  const futureOnly = structuredClone(recorded);
  await assert.rejects(load(futureOnly, { publish: true }), /course_json_recorded_schedule_invalid/);
  recorded.run.sessions = [{ starts_at: "2020-09-11T08:00:00Z", ends_at: "2020-09-11T10:00:00Z" }];
  await assert.rejects(load(recorded), /course_json_recorded_terms_invalid/);
  const historicalRequest = randomUUID();
  const historical = await load(recorded, { publish: true, request: historicalRequest });
  assert.deepEqual(await load(recorded, { publish: true, request: historicalRequest }), historical);
  assert.equal(await state(historical.job_id), "filled");
  assert.equal(await sql(`select published from public.course_runs where id=${q(historical.course_run_id)}`), "t");
  assert.equal(await sql(`select count(*) from public.job_claims claim join public.assignment_sessions slot on claim.id=slot.claim_id
    where claim.job_id=${q(historical.job_id)} and claim.lecturer_id=${q(lecturer)} and claim.status='confirmed'
    and claim.total_amount=0 and slot.starts_at='2020-09-11T08:00:00Z'`), "1");
  assert.equal(await sql(`select count(*) from private.job_commission_offers where job_id=${q(historical.job_id)}`), "0");
  assert.equal(await sql(`select count(*) from public.notifications where resource_id=${q(historical.job_id)}`), "0");
  const historicalFinance = await financeCourses("2020-09-11", "2020-09-11");
  const [historicalFinanceCourse] = historicalFinance.items;
  assert.equal(historicalFinanceCourse.job_id,historical.job_id);
  assert.equal(historicalFinanceCourse.title,recorded.course.title);
  assert.deepEqual([historicalFinanceCourse.state,historicalFinanceCourse.company_internal,historicalFinanceCourse.confirmed_fee],
    ["completed",true,"0.00"]);
  assert.equal(historicalFinance.summary.currencies[0].missing_gross,0);
  const prices = (entries, who = admin) =>
    rpc(who, `save_internal_course_prices(${q(JSON.stringify(entries))}::jsonb)`);
  const customerPrice = { job_id: historical.job_id, amount: 5250, expected: null };
  await assert.rejects(prices([customerPrice], lecturer), /42501/);
  assert.equal(await prices([customerPrice]), 1);
  assert.equal(await prices([customerPrice]), 0);
  await assert.rejects(prices([{ ...customerPrice, amount: 5500 }]), /PT409/);
  const rate = {mode:"per_teaching_unit", rate:2625, pause:30};
  const priced = {...customerPrice, expected:5250, calculation:rate};
  await assert.rejects(prices([{...priced, amount: 5251}]), /22023/);
  assert.equal(await prices([priced]), 1);
  assert.equal(await prices([priced]), 0);
  assert.equal(await prices([customerPrice]), 0);
  assert.deepEqual((await rpc(admin, `internal_course_price(${q(historical.job_id)})`)).calculation, rate);
  assert.equal(await prices([{...priced,calculation:{...rate,units:2}}]), 1);
  // The historical course runs 10:00–12:00 Berlin time. Breaks arrive
  // out of order and are deducted once, in elapsed local teaching time.
  const breaks = [
    { index: 0, start: "11:00", end: "11:15" },
    { index: 0, start: "10:30", end: "10:45" },
  ];
  const hourly = { mode: "per_hour", rate: 3500, breaks };
  // An old empty editor must not silently report saving a different basis
  // just because another operator recorded the same total.
  await assert.rejects(prices([{ ...customerPrice, calculation: hourly }]), /PT409/);
  assert.equal(await prices([{ ...priced, calculation: hourly }]), 1);
  assert.deepEqual((await rpc(admin, `internal_course_price(${q(historical.job_id)})`)).calculation, hourly);
  await assert.rejects(prices([{ ...priced, amount: 5250.01, calculation: hourly }]), /22023/);
  const capped = { mode: "per_teaching_unit", rate: 5250, max_units: 1 };
  // The proposed total also matches without any deduction, so these failures
  // must be due to invalid windows or incompatible fields.
  for (const invalid of [
    { breaks: [] },
    { breaks: [{ ...breaks[0], index: 1 }] },
    { breaks: [{ ...breaks[0], start: "09:59" }] },
    { breaks: [{ ...breaks[0], end: "12:01" }] },
    { breaks: [{ ...breaks[0], start: "11:15" }] },
    { breaks: [{ ...breaks[0], start: "10:69" }] },
    { breaks: [...breaks, { index: 0, start: "10:40", end: "10:50" }] },
    { breaks, pause: 0 },
    { breaks, units: 2 },
    { max_units: 32.01, units: 1 },
    { mode: "per_hour", rate: 2625 },
  ]) {
    await assert.rejects(prices([{ ...priced, calculation: { ...capped, ...invalid } }]), /22023/);
  }
  assert.equal(await prices([{ ...priced, calculation: { ...capped, units: 2 } }]), 1);
  assert.equal(await prices([{...priced,calculation:{mode:"per_day",rate:5250}}]), 1);
  const pricedInternal = (await financeCourses("2020-09-11", "2020-09-11")).items[0];
  assert.deepEqual([pricedInternal.confirmed_fee,pricedInternal.gross,pricedInternal.platform], ["0.00","5250.00","5250.00"]);
  const period = await rpc(admin, "finance_forecast('2020-09-01','2020-10-01','confirmed'::text)");
  const preview = await rpc(admin, "finance_forecast('2020-09-01','2020-10-01','browser_confirmed'::text)");
  assert.deepEqual(preview.months.map(m => [m.accepted_gross_known,m.priced_lecturer_cost,m.accepted_margin_known]),[[5250,0,null]]);
  assert.deepEqual(period.months.map((month) => [
    month.accepted_lecturer_cost,month.accepted_gross_known,month.accepted_margin_known,
    month.confirmed_count,month.internal_count,month.unpriced_internal_count,
  ]), [[0,5250,5250,1,1,0]]);
  assert.equal(await sql(`select count(*) from public.invoice_items item join public.job_claims claim on claim.id=item.claim_id
    where claim.job_id=${q(historical.job_id)}`), "0");
  const historicalExport = (await dump(historical.job_id, { assignee: true })).offer;
  assert.equal(historicalExport.publication, "recorded");
  assert.equal(historicalExport.assignee.display_name, instructor);
  assert.equal(historicalExport.pricing, undefined);
  assert.equal((await dump(historical.job_id)).offer.assignee, undefined);
  const ongoing = structuredClone(recorded);
  // The lecturer has a valid agreement for this company but has not selected the offer topic.
  ongoing.offer.topics = [requiredTopic];
  ongoing.run.sessions = [{ starts_at: "2020-09-12T08:00:00Z", ends_at: "2020-09-12T10:00:00Z" }, ...futureOnly.run.sessions];
  const inProgress = await load(ongoing, { publish: true });
  assert.equal(await state(inProgress.job_id), "filled");
  const [ongoingFinanceCourse] = (await financeCourses("2064-09-01", "2064-09-01")).items;
  assert.equal(ongoingFinanceCourse.job_id,inProgress.job_id);
  assert.deepEqual([ongoingFinanceCourse.state,ongoingFinanceCourse.fee_in_period],["in_progress",false]);
  assert.equal(await sql(`select private.job_subject_matches(${q(inProgress.job_id)},${q(lecturer)})`), "f");
  assert.equal(await sql(`select count(*) from public.job_sessions where job_id=${q(inProgress.job_id)}`), "2");

  const block = structuredClone(recorded);
  block.run.sessions = [
    { starts_at: "2019-10-24T08:00:00Z", ends_at: "2019-10-24T09:30:00Z" },
    { starts_at: "2019-10-24T11:00:00Z", ends_at: "2019-10-24T12:30:00Z" },
    { starts_at: "2019-10-25T08:00:00Z", ends_at: "2019-10-25T08:45:00Z" },
  ];
  const splitDay = await load(block, { publish: true });
  const splitPrice = {
    job_id: splitDay.job_id, amount: 140, expected: null,
    calculation: { mode: "per_teaching_unit", rate: 40, max_units: 2.5,
      breaks: [{ index: 1, start: "13:15", end: "14:00" }] },
  };
  // (2 + 1) capped at 2.5, plus 1 UE on the following day.
  await assert.rejects(prices([{ ...splitPrice, amount: 160 }]), /22023/);
  assert.equal(await prices([splitPrice]), 1);
  block.run.sessions = [{ starts_at: "2019-10-26T23:00:00Z", ends_at: "2019-10-27T03:00:00Z" }];
  const fold = await load(block, { publish: true });
  await assert.rejects(prices([{
    job_id: fold.job_id, amount: 5250, expected: null, calculation: { ...capped, breaks: [
      { index: 0, start: "02:10", end: "02:15" },
    ] },
  }]), /22023/);

  block.run.sessions = [{ starts_at: "2019-10-28T21:00:00Z", ends_at: "2019-10-28T23:00:00Z" }];
  const midnight = await load(block, { publish: true });
  assert.equal(await prices([{ ...customerPrice, job_id: midnight.job_id, calculation: capped }]), 1);
  block.run.sessions = [{ starts_at: "2019-10-29T21:00:00Z", ends_at: "2019-10-30T00:00:00Z" }];
  const overnight = await load(block, { publish: true });
  await assert.rejects(prices([{ ...customerPrice, job_id: overnight.job_id, calculation: capped }]), /22023/);

  // An explicit account distinguishes two active lecturers with the same name.
  await takeoverLecturerFixtures(sql, [duplicate]);
  await sql(`update public.profiles set display_name=${q(instructor)} where id=${q(duplicate)}`);
  const accountPackage = structuredClone(internalStaffingPackage);
  accountPackage.run.sessions = [{ starts_at: "2064-12-10T09:00:00Z", ends_at: "2064-12-10T11:00:00Z" }];
  const accountBatch = (value, { who = admin, request = randomUUID(), destination = company } = {}) =>
    rpc(who, `import_course_json_batch_item(${q(request)},${q(destination)},${q(JSON.stringify(value))}::jsonb,true,false)`);
  const withAccount = (pkg, account_id, display_name = instructor) => ({
    ...pkg, offer: { ...pkg.offer, assignee: { display_name, account_id } },
  });
  const beforeAccountChoices = await sql("select count(*) from public.jobs");
  await assert.rejects(() => accountBatch(accountPackage), /course_json_assignee_unresolved/);
  await assert.rejects(() => accountBatch(withAccount(accountPackage, lecturer, "Fictional former display name")), /course_json_assignee_unresolved/);
  await assert.rejects(() => accountBatch(withAccount(accountPackage, "invalid UUID")), /22023/);
  await assert.rejects(() => accountBatch(withAccount(accountPackage, lecturer), { who: lecturer }), /42501/);
  assert.equal(await sql("select count(*) from public.jobs"), beforeAccountChoices);
  const accountRequest = randomUUID();
  const namedAccount = withAccount(accountPackage, lecturer);
  const accountReceipt = await accountBatch(namedAccount, { request: accountRequest });
  assert.deepEqual(await accountBatch(namedAccount, { request: accountRequest }), accountReceipt);
  await assert.rejects(() => accountBatch(withAccount(accountPackage, duplicate), { request: accountRequest }), /PT409/);
  assert.equal(await state(accountReceipt.job_id), "filled");
  assert.equal(await sql(`select lecturer_id from public.job_claims where job_id=${q(accountReceipt.job_id)} and status='confirmed'`), lecturer);
  assert.deepEqual((await dump(accountReceipt.job_id, { assignee: true })).offer.assignee, { display_name: instructor });
  const directCompany = randomUUID();
  await sql(`insert into public.organisations(id,name) values (${q(directCompany)},'Fictional direct staffing company')`);
  const direct = await accountBatch(withAccount(accountPackage, duplicate), { destination: directCompany });
  assert.equal(await state(direct.job_id), "filled");
  assert.equal(await sql(`select lecturer_id from public.job_claims where job_id=${q(direct.job_id)} and status='confirmed'`), duplicate);
  const pastDirect = structuredClone(recorded);
  pastDirect.run.sessions = [{ starts_at: "2020-09-10T08:00:00Z", ends_at: "2020-09-10T10:00:00Z" }];
  const directRecorded = await accountBatch(withAccount(pastDirect, duplicate), { destination: directCompany });
  assert.equal(await sql(`select lecturer_id from public.job_claims where job_id=${q(directRecorded.job_id)} and status='confirmed'`), duplicate);
  assert.equal(await sql(`select count(*) from private.company_lecturers where organisation_id=${q(directCompany)}`), "0");
  assert.equal(await sql('select count(*) from private.course_json_staffing_context'), "0");
  assert.equal(await sql(`select private.job_lecturer_blocked(${q(direct.job_id)},${q(lecturer)})`), "t");
  await sql(`insert into private.company_lecturer_blocks(organisation_id,lecturer_id,blocked,version)
    values (${q(directCompany)},${q(duplicate)},true,1)`);
  const blockedDirect = structuredClone(accountPackage);
  blockedDirect.run.sessions = [{ starts_at: "2064-12-11T09:00:00Z", ends_at: "2064-12-11T11:00:00Z" }];
  await assert.rejects(() => accountBatch(withAccount(blockedDirect, duplicate), { destination: directCompany }), /course_json_assignee_ineligible/);
  assert.equal(await sql('select count(*) from private.course_json_staffing_context'), "0");


  // An independent lecturer can be selected explicitly for a priced offer even
  // when another active teacher has the same name. The commercial allocation
  // still owns the live agreement, calendar, exact fee and ledger checks.
  const marketplace = coursePackage("12", {
    title: "Fictional marketplace lecturer assignment",
    pricing: paid.offer.pricing,
  });
  const pricedAccount = withAccount(marketplace, duplicate);
  const picker = (who, ids = [company], search = "  fIcTiOnAl JSON Instructor  ", limit = 30) =>
    rpc(who, `course_json_marketplace_lecturer_candidates(array[${ids.map(q).join(",")}]::uuid[],${q(search)},${limit})`);
  const bothAccounts = [lecturer, duplicate].sort().map((id) => ({ id, display_name: instructor }));
  assert.deepEqual(await picker(admin), bothAccounts);
  assert.deepEqual(await picker(manager, [company], instructor, 1), bothAccounts.slice(0, 1));
  await assert.rejects(() => actor(admin, `set local request.method='GET';
    select public.course_json_marketplace_lecturer_candidates(p_search=>${q(instructor)})`), /PT405/);
  await assert.rejects(() => picker(contact), /42501/);
  await assert.rejects(() => picker(lecturer), /42501/);
  await assert.rejects(() => picker(admin, [archivedCompany]), /22023/);
  await assert.rejects(() => picker(admin, [company], "%".repeat(121)), /22023/);
  await assert.rejects(() => picker(admin, [company], "", 51), /22023/);
  assert.deepEqual(await picker(admin, [company], "%"), []);
  await sql(`insert into private.company_lecturer_blocks(organisation_id,lecturer_id,blocked,version)
    values (${q(otherCompany)},${q(duplicate)},true,1), (${q(company)},${q(duplicate)},true,1)`);
  assert.deepEqual(await picker(manager, [company, otherCompany]), [{ id: lecturer, display_name: instructor }]);
  assert.deepEqual(await picker(admin, []), bothAccounts);
  const beforePricedAccount = await sql("select count(*) from public.jobs");
  await assert.rejects(() => accountBatch(pricedAccount), /course_json_assignee_ineligible/);
  const blockedNetAccount = withAccount(coursePackage("12"), duplicate);
  await assert.rejects(() => accountBatch(blockedNetAccount), /course_json_assignee_ineligible/);
  await assert.rejects(() => accountBatch(pricedAccount, { who: contact }), /42501/);
  const companyRequest = withAccount(coursePackage("12", {
    pricing: { basis: "gross", amount: 400, total_amount: 800, currency, rate_unit: "per_hour" },
  }), duplicate);
  await assert.rejects(() => rpc(contact,
    `company_import_course_json(${q(randomUUID())},${q(company)},${q(JSON.stringify(companyRequest))}::jsonb)`), /PT403/);
  await takeoverCompanyFixture(sql, admin, company);
  await assert.rejects(() => rpc(contact,
    `company_import_course_json(${q(randomUUID())},${q(company)},${q(JSON.stringify(companyRequest))}::jsonb)`), /22023/);
  assert.equal(await sql("select count(*) from public.jobs"), beforePricedAccount);
  await sql(`update private.company_lecturer_blocks set blocked=false,version=2
    where organisation_id=${q(company)} and lecturer_id=${q(duplicate)};`);
  assert.deepEqual(await picker(manager), bothAccounts);
  assert.deepEqual(await picker(manager, [company, otherCompany]), [{ id: lecturer, display_name: instructor }]);
  await assert.rejects(() => accountBatch(withAccount(marketplace, duplicate, "Former name")), /course_json_assignee_unresolved/);
  await assert.rejects(() => accountBatch({ ...marketplace, offer: { ...marketplace.offer, assignee: { display_name: instructor } } }), /course_json_assignee_unresolved/);
  const pricedRequest = randomUUID();
  const pricedReceipt = await accountBatch(pricedAccount, { request: pricedRequest });
  assert.deepEqual(await accountBatch(pricedAccount, { request: pricedRequest }), pricedReceipt);
  assert.equal(await state(pricedReceipt.job_id), "filled");
  assert.deepEqual(JSON.parse(await sql(`select jsonb_build_array(
      claim.lecturer_id, claim.total_amount, ledger.gross_total_amount, ledger.platform_total_amount,
      ledger.lecturer_net_total_amount, ledger.currency, claim.contract_id is not null)
    from public.job_claims claim join private.claim_revenue_ledger ledger on ledger.claim_id=claim.id
    where claim.job_id=${q(pricedReceipt.job_id)} and claim.status='confirmed'`)),
    [duplicate, 508, 800, 292, 508, currency, true]);
  const publicReceipt = await accountBatch({
    ...marketplace,
    offer: { ...marketplace.offer, title: "Fictional unassigned marketplace offer" },
  });
  assert.equal(await state(publicReceipt.job_id), "published");
  assert.equal(await sql(`select count(*) from public.job_claims where job_id=${q(publicReceipt.job_id)}`), "0");

  // Recorded blocks keep their original staffing-only behavior with an ID.
  const historicalAccount = withAccount(recorded, lecturer);
  historicalAccount.run.sessions = [{ starts_at: "2020-09-13T08:00:00Z", ends_at: "2020-09-13T10:00:00Z" }];
  const historicalAccountReceipt = await accountBatch(historicalAccount);
  assert.equal(await state(historicalAccountReceipt.job_id), "filled");
  assert.equal(await sql(`select lecturer_id from public.job_claims where job_id=${q(historicalAccountReceipt.job_id)} and status='confirmed'`), lecturer);
  assert.equal(await sql(`select count(*) from private.job_commission_offers where job_id=${q(historicalAccountReceipt.job_id)}`), "0");

  // The internal order is a single staffing and revenue transaction. A
  // customer price must never become the lecturer's claim or an invoice.
  const pricedInternalPackage = (pkg, amount) => ({
    ...pkg, offer: { ...pkg.offer, internal_customer_price: amount },
  });
  const upcoming = structuredClone(historicalAccount);
  upcoming.offer.publication = "published";
  upcoming.run.sessions = [{ starts_at: "2064-12-15T08:00:00Z", ends_at: "2064-12-15T10:00:00Z" }];
  const pricedUpcoming = pricedInternalPackage(upcoming, 5500);
  const beforePrices = await sql("select count(*) from public.jobs");
  for (const invalid of [0, -1, 0.001, 1000001, "5500"]) {
    await assert.rejects(accountBatch(pricedInternalPackage(upcoming, invalid)), /22023/);
  }
  await assert.rejects(accountBatch(pricedInternalPackage(pricedAccount, 5500)), /22023/);
  await assert.rejects(accountBatch(pricedUpcoming, { who: lecturer }), /42501/);
  assert.equal(await sql("select count(*) from public.jobs"), beforePrices);

  const prior = structuredClone(historicalAccount);
  prior.run.sessions = [{ starts_at: "2020-07-14T08:00:00Z", ends_at: "2020-07-14T10:00:00Z" }];
  for (const [payload, amount] of [[pricedInternalPackage(prior, 9460), 9460], [pricedUpcoming, 5500]]) {
    const request = randomUUID();
    const receipt = await accountBatch(payload, { request });
    assert.equal(await state(receipt.job_id), "filled");
    assert.deepEqual(await accountBatch(payload, { request }), receipt);
    await assert.rejects(accountBatch(pricedInternalPackage(payload, amount + 1), { request }), /PT409/);
    const day = payload.run.sessions[0].starts_at.slice(0, 10);
    const { items } = await financeCourses(day, day);
    assert.deepEqual(items.map((row) => [row.job_id, row.confirmed_fee, row.gross, row.platform]),
      [[receipt.job_id, "0.00", amount.toFixed(2), amount.toFixed(2)]]);
    assert.deepEqual(await rpc(admin, `internal_course_price(${q(receipt.job_id)})`),
      { currency: "EUR", amount, calculation: null });
    await assert.rejects(rpc(lecturer, `internal_course_price(${q(receipt.job_id)})`), /42501/);
    assert.equal((await dump(receipt.job_id, { assignee: true })).offer.internal_customer_price, amount);
  }

  // A package uploaded again after a legacy import must attach the missing
  // price only to the same account, never duplicate the course or reprice it.
  const backfill = pricedInternalPackage(historicalAccount, 3500);
  const beforeBackfill = await sql("select count(*) from public.jobs");
  await assert.rejects(accountBatch(withAccount(backfill, duplicate)), /PT409/);
  assert.equal((await rpc(admin, `internal_course_price(${q(historicalAccountReceipt.job_id)})`)).amount, null);
  const repaired = await accountBatch(backfill);
  assert.equal(repaired.job_id, historicalAccountReceipt.job_id);
  assert.equal(repaired.course_run_id, historicalAccountReceipt.course_run_id);
  await assert.rejects(accountBatch(pricedInternalPackage(backfill, 3800)), /PT409/);
  assert.equal((await rpc(admin, `internal_course_price(${q(repaired.job_id)})`)).amount, 3500);
  assert.equal(await sql("select count(*) from public.jobs"), beforeBackfill);
  console.log("PASS Internal course import, confirmed revenue, zero personal fee and exact-account price recovery");

  // Parallel delivery is an explicit new command. Repeating that command
  // returns its receipt. A different lecturer can use the same time slot.
  const second = randomUUID();
  await sql(`insert into auth.users(id,email_confirmed_at) values (${q(second)},now());
    insert into public.user_roles(user_id,role) values(${q(second)},'lecturer');
    update public.profiles set display_name='Second lecturer' where id=${q(second)}`);
  await takeoverLecturerFixtures(sql, [second]);
  const parallel = withAccount(pricedUpcoming, second, "Second lecturer");
  const explicitCopy = (value, request) =>
    rpc(admin, `import_course_json_batch_item(${q(request)},${q(company)},${q(JSON.stringify(value))}::jsonb,true,true)`);
  const selectJob = (pkg, id) => ({...pkg, offer: {...pkg.offer, existing_job_id: id}});
  const original = await accountBatch(pricedUpcoming);
  await assert.rejects(accountBatch(parallel), /PT409/);
  const copyRequest = randomUUID();
  const copy = await explicitCopy(parallel, copyRequest);
  assert.notEqual(copy.course_run_id, original.course_run_id);
  assert.notEqual(copy.job_id, original.job_id);
  assert.deepEqual(await explicitCopy(parallel, copyRequest), copy);
  await assert.rejects(accountBatch(parallel, {request: copyRequest}), /PT409/);
  assert.deepEqual(await accountBatch(pricedUpcoming), original);
  assert.deepEqual(await accountBatch(parallel), copy);
  assert.deepEqual(await accountBatch(selectJob(parallel, copy.job_id)), copy);
  await assert.rejects(accountBatch(selectJob(parallel, original.job_id)), /PT409/);
  await assert.rejects(explicitCopy(selectJob(parallel, copy.job_id), randomUUID()), /22023/);
  await assert.rejects(explicitCopy(parallel, randomUUID()), /course_json_assignee_ineligible|23P01/);
  assert.equal(Number(await sql("select count(*) from public.jobs")), Number(beforeBackfill) + 1);

  const vacant = structuredClone(upcoming);
  vacant.run.sessions = [{ starts_at: "2064-12-19T08:00:00Z", ends_at: "2064-12-19T10:00:00Z" }];
  delete vacant.offer.assignee;
  const open = await accountBatch(vacant);
  const reviewed = withAccount(pricedInternalPackage(vacant, 5500), lecturer);
  await assert.rejects(accountBatch(reviewed), /PT409/);
  await assert.rejects(accountBatch(selectJob(reviewed, randomUUID())), /PT409/);
  assert.equal(await state(open.job_id), "published");
  const staffedExisting = await accountBatch(selectJob(reviewed, open.job_id));
  assert.equal(staffedExisting.job_id, open.job_id);
  assert.equal(await state(open.job_id), "filled");
  assert.equal(await sql(`select lecturer_id from public.job_claims where job_id=${q(open.job_id)} and status='confirmed'`), lecturer);
  assert.equal((await rpc(admin, `internal_course_price(${q(open.job_id)})`)).amount, 5500);
  console.log("PASS Reviewed parallel runs, explicit open assignment and safe receipt retries");

  // Both administrative roles can complete a staff batch beyond the customer quota.
  await sql(`insert into private.client_course_requests(organisation_id, requested_by, client_id, payload)
    select ${q(company)}, actor_id, gen_random_uuid(), '{}'::jsonb
    from unnest(array[${q(admin)}::uuid,${q(manager)}::uuid]) actor_ids(actor_id)
    cross join generate_series(1, 20)`);
  const publishBatchOffer = (who, month, request) => {
    const offer = coursePackage(month, { pricing: paid.offer.pricing });
    return rpc(who, `import_course_json_batch_item(${q(request)},${q(company)},${q(JSON.stringify(offer))}::jsonb,true,false)`);
  };
  const batchRequest = randomUUID();
  const batchOffer = await publishBatchOffer(admin, "10", batchRequest);
  assert.equal(await state(batchOffer.job_id), "published");
  const managerBatchOffer = await publishBatchOffer(manager, "11", randomUUID());
  assert.equal(await state(managerBatchOffer.job_id), "published");
  await sql(`insert into private.client_course_requests(organisation_id, requested_by, client_id, payload)
    select ${q(company)}, ${q(admin)}, gen_random_uuid(), '{}'::jsonb
    from generate_series(1, 120 - (select count(*)::integer from private.client_course_requests where requested_by=${q(admin)}))`);
  await assert.rejects(() => publishBatchOffer(admin, "12", randomUUID()), /54000/);
  assert.deepEqual(await publishBatchOffer(admin, "10", batchRequest), batchOffer);

  // The import's roster read does not grant discovery or permission to edit it.
  await sql("delete from public.role_permissions where role='management' and permission='organisations.manage'");
  const managerRoster = await rpc(manager, `company_lecturer_roster(${q(company)})`);
  assert.deepEqual(managerRoster.members, [{ id: lecturer, display_name: instructor }]);
  assert.deepEqual(managerRoster.candidates, []);
  assert.equal(managerRoster.can_add, false);
  assert.deepEqual(await picker(manager), bothAccounts);
  await assert.rejects(() => rpc(manager, `set_company_lecturer(${q(company)},${q(duplicate)},false)`), /42501/);
  await assert.rejects(() => rpc(lecturer, `company_lecturer_roster(${q(company)})`), /42501/);

  // Import review uses one name-and-ID projection for all destinations. Verify
  // it against the two existing selectors using fictional reviewed accounts.
  const uuidArray = (ids) => `array[${ids.map(q).join(",")}]::uuid[]`;
  const rosterPicker = (who, rosterIds, marketIds, search = "", limit = 30) =>
    rpc(who, `course_json_lecturer_candidates(${uuidArray(rosterIds)},${uuidArray(marketIds)},${q(search)},${limit})`);
  const [former, firstMarket, literal] = Array.from({length: 3}, randomUUID);
  await sql(`
    insert into auth.users(id,email,email_confirmed_at) values
      ${[former, firstMarket, literal].map(id => `(${q(id)},${q(id + "@example.invalid")},now())`).join(",")};
    update public.profiles set display_name = case id
      when ${q(former)} then 'Former fictional lecturer'
      when ${q(firstMarket)} then 'An independent synthetic lecturer'
      else '  Élias %_ Übung  ' end
      where id in (${[former, firstMarket, literal].map(q).join(",")});
    insert into public.user_roles(user_id,role) values
      (${q(firstMarket)},'lecturer'),(${q(literal)},'senior_lecturer');
    insert into private.company_lecturers(organisation_id,lecturer_id) values
      (${q(otherCompany)},${q(lecturer)}),(${q(otherCompany)},${q(duplicate)}),
      (${q(otherCompany)},${q(former)}),(${q(company)},${q(former)}),
      (${q(otherCompany)},${q(literal)}),(${q(company)},${q(literal)});
  `);
  const otherRoster = await rpc(manager, `company_lecturer_roster(${q(otherCompany)})`);
  assert.equal(otherRoster.members.some(({id}) => id === former), false);
  const currentRoster = await rpc(manager, `company_lecturer_roster(${q(company)})`);
  const sharedRows = currentRoster.members.filter(({id}) =>
    otherRoster.members.some((member) => member.id === id));
  assert.deepEqual(await rosterPicker(manager, [company, otherCompany], []), sharedRows);
  assert.deepEqual(await rosterPicker(manager, [otherCompany, company, company], []), sharedRows);
  assert.deepEqual(await rosterPicker(manager, [company, otherCompany], [], "", 1), sharedRows.slice(0, 1));
  assert.deepEqual(await rosterPicker(manager, [company, otherCompany], [], "  %_ ÜBung  "),
    [{ id: literal, display_name: "  Élias %_ Übung  " }]);
  assert.deepEqual(await rosterPicker(manager, [company], [otherCompany], "ÉLIAS %_"),
    [{ id: literal, display_name: "Élias %_ Übung" }]);
  for (const limit of [1, 30, 50]) {
    const oldMarket = await picker(manager, [otherCompany], "", limit);
    assert.deepEqual(await rosterPicker(manager, [], [otherCompany], "", limit), oldMarket);
    assert.deepEqual(await rosterPicker(manager, [company, otherCompany], [otherCompany], "", limit),
      oldMarket.filter(({id}) => sharedRows.some((member) => member.id === id)));
  }
  const emptyCompany = randomUUID();
  await sql(`insert into public.organisations(id,name) values (${q(emptyCompany)},'Fictional empty roster')`);
  assert.deepEqual(await rosterPicker(manager, [emptyCompany, company], [otherCompany]), []);
  await assert.rejects(() => rosterPicker(contact, [company], []), /42501/);
  await assert.rejects(() => rosterPicker(lecturer, [company], []), /42501/);
  assert.deepEqual(await rosterPicker(admin, [], [], instructor), bothAccounts);
  await assert.rejects(() => rosterPicker(contact, [], []), /42501/);
  await assert.rejects(() => rosterPicker(admin, [archivedCompany], [otherCompany]), /22023/);
  await assert.rejects(() => rosterPicker(admin, [company], [randomUUID()]), /22023/);
  await assert.rejects(() => rosterPicker(admin, Array(121).fill(company), []), /22023/);
  await assert.rejects(() => rosterPicker(admin, [company], [], "x".repeat(121)), /22023/);
  await assert.rejects(() => rosterPicker(admin, [company], [], "", 51), /22023/);
  await assert.rejects(() => actor(admin, `set local request.method='GET';
    select public.course_json_lecturer_candidates(${uuidArray([company])},${uuidArray([])})`), /PT405/);
  assert.equal(await sql("select has_function_privilege('anon','public.course_json_lecturer_candidates(uuid[],uuid[],text,integer)','EXECUTE')"), "f");
  assert.equal(await sql("select has_function_privilege('service_role','public.course_json_lecturer_candidates(uuid[],uuid[],text,integer)','EXECUTE')"), "f");
  await sql("delete from public.role_permissions where role='management' and permission='jobs.manage'");
  await assert.rejects(() => picker(manager), /42501/);
  await assert.rejects(() => rosterPicker(manager, [company], []), /42501/);
  assert.equal(await sql("select has_function_privilege('anon','public.course_json_marketplace_lecturer_candidates(uuid[],text,integer)','EXECUTE')"), "f");
  assert.equal(await sql("select has_function_privilege('service_role','public.course_json_marketplace_lecturer_candidates(uuid[],text,integer)','EXECUTE')"), "f");
  assert.equal(await sql("select has_function_privilege('authenticated','private.course_json_assignee_id(jsonb,boolean)','EXECUTE')"), "f");

  console.log("Portable offers, private pricing, native publication, company account selection and recorded staffing verified.");
});
