/** Test exact fixed daily margins through native authoring, quotes and accepted revenue. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";
import { takeoverLecturerFixtures } from "./testing/takeover-fixtures.mjs";

await withTestDatabase("fixed_daily_platform", async ({ sql, actor }) => {
  const [admin, manager, teacher, company, org, run, template] = Array.from({ length: 7 }, () => randomUUID());
  await sql(`insert into auth.users(id) values (${q(admin)}),(${q(manager)}),(${q(teacher)}),(${q(company)});
    insert into public.user_roles(user_id,role) values
      (${q(admin)},'admin'),(${q(manager)},'management'),(${q(teacher)},'lecturer'),(${q(company)},'client');
    insert into public.organisations(id,name) values (${q(org)},'Fictional fixed fee company');
    insert into public.course_templates(id,title) values (${q(template)},'Fictional fixed fee template');
    insert into public.course_runs(id,template_id,organisation_id,time_zone,delivery_type)
      values (${q(run)},${q(template)},${q(org)},'Europe/Berlin','online');
    insert into public.course_sessions(course_run_id,starts_at,ends_at) values
      (${q(run)},'2042-06-07T08:00:00+02:00','2042-06-07T10:00:00+02:00'),
      (${q(run)},'2042-06-07T23:30:00+02:00','2042-06-08T00:00:00+02:00'),
      (${q(run)},'2042-06-08T09:00:00+02:00','2042-06-08T10:00:00+02:00');`);
  await takeoverLecturerFixtures(sql, [teacher]);
  const rpc = (who, expression) => actor(who, `select ${expression}`);
  const json = (data) => `${q(JSON.stringify(data))}::jsonb`;
  const base = {
    title: "Fictional fixed daily course", description: "Fictional planning brief",
    time_zone: "Europe/Berlin", delivery_type: "online", gross_amount: 1234.56,
    gross_total_amount: 1234.56, currency: "EUR", rate_unit: "fixed_total", status: "published",
    terms: "Fictional reviewed terms", requires_contract: false, topic_ids: [],
    platform_share_per_teaching_day: 137.13,
    sessions: [
      { starts_at: "2042-06-07T08:00:00+02:00", ends_at: "2042-06-07T10:00:00+02:00" },
      { starts_at: "2042-06-07T23:30:00+02:00", ends_at: "2042-06-08T00:00:00+02:00" },
      { starts_at: "2042-06-08T09:00:00+02:00", ends_at: "2042-06-08T10:00:00+02:00" },
    ],
  };
  const standalone = (who, body = base, request = randomUUID(), percent = "null") =>
    rpc(who, `public.create_capacity_job(${json(body)},1,${q(request)},${q(org)},${percent})`);
  const policy = (who, job) => rpc(who, `public.commission_offer_policy(${q(job)})`).then(JSON.parse);
  const detail = (who, job) => rpc(who, `public.job_detail(${q(job)})`).then(JSON.parse);
  const split = (job) => sql(`select jsonb_build_array(gross_total_amount,lecturer_net_total_amount,
    platform_total_amount,platform_share_per_teaching_day) from private.job_commission_offers where job_id=${q(job)}`).then(JSON.parse);

  const request = randomUUID();
  const job = await standalone(admin, base, request);
  assert.equal(await standalone(admin, base, request), job);
  await assert.rejects(standalone(admin, { ...base, platform_share_per_teaching_day: 137.14 }, request), /22023/);
  await assert.rejects(standalone(admin, base, randomUUID(), "21.5"), /22023/);
  await assert.rejects(standalone(admin, { ...base, platform_share_per_teaching_day: 137.131 }), /22023/);
  await assert.rejects(standalone(admin, { ...base, platform_share_per_teaching_day: 618 }), /22023/);
  await assert.rejects(standalone(teacher), /42501/);
  await assert.rejects(standalone(company), /42501/);
  assert.deepEqual(await split(job), [1234.56, 960.30, 274.26, 137.13]);
  const record = await policy(admin, job);
  assert.equal(record.platform_total_amount, 274.26);
  assert.equal(record.platform_share_per_teaching_day, 137.13);
  assert.equal(record.platform_percent_override, undefined);
  assert.equal(Math.round((1234.56 * record.regular_lecturer_percent) / 100 * 100) / 100 === 960.30, false);
  const offer = await detail(teacher, job);
  assert.equal(offer.total_amount, 960.30);
  assert.equal(offer.amount, 960.30);
  for (const field of ["platform_share_per_teaching_day", "platform_total_amount", "gross_total_amount"])
    assert(!Object.hasOwn(offer, field));
  await assert.rejects(policy(teacher, job), /42501/);
  await assert.rejects(policy(company, job), /42501/);
  await assert.rejects(policy(manager, job), /42501/);
  console.log("PASS Two half-open local days give an exact cent result that the rounded percentage cannot reproduce; projections preserve scope");

  const claim = await rpc(teacher, `public.claim_job(${q(job)},${q(randomUUID())},${offer.terms_version})`).then(JSON.parse);
  assert.equal(claim.status, "confirmed");
  const accepted = await sql(`select jsonb_build_array(ledger.gross_total_amount,ledger.lecturer_net_total_amount,ledger.platform_total_amount,
    claim.total_amount) from private.claim_revenue_ledger ledger join public.job_claims claim on claim.id=ledger.claim_id where ledger.claim_id=${q(claim.claim_id)}`).then(JSON.parse);
  assert.deepEqual(accepted, [1234.56, 960.30, 274.26, 960.30]);
  await assert.rejects(rpc(admin, `public.set_job_commission(${q(job)},1400,1400,null)`), /22023/);
  await assert.rejects(rpc(admin, `public.set_job_commission_daily(${q(job)},1400,1400,150)`), /22023/);
  assert.deepEqual(await sql(`select jsonb_build_array(ledger.gross_total_amount,ledger.lecturer_net_total_amount,
    ledger.platform_total_amount,claim.total_amount) from private.claim_revenue_ledger ledger
    join public.job_claims claim on claim.id=ledger.claim_id where ledger.claim_id=${q(claim.claim_id)}`).then(JSON.parse), accepted);
  assert.deepEqual(await split(job), [1234.56, 960.30, 274.26, 137.13]);
  console.log("PASS The native confirmed claim captures immutable customer, lecturer and platform totals");

  const defaults = await rpc(manager, `public.course_run_job_defaults(${q(run)})`).then(JSON.parse);
  const courseOffer = { status: "draft", gross_amount: 500, gross_total_amount: 1000, currency: "EUR", rate_unit: "per_day",
    terms: "Fictional course terms", requires_contract: false, source_revision: defaults.source_revision,
    platform_share_per_teaching_day: 123.45 };
  const courseRequest = randomUUID();
  const createCourse = (body) => rpc(manager, `public.create_course_run_job(${q(run)},${json(body)},null,${q(courseRequest)})`);
  const courseJob = await createCourse(courseOffer);
  assert.equal(await createCourse(courseOffer), courseJob);
  await assert.rejects(createCourse({ ...courseOffer, platform_share_per_teaching_day: 122.45 }), /22023/);
  assert.deepEqual(await split(courseJob), [1000, 753.10, 246.90, 123.45]);
  assert.equal((await policy(manager, courseJob)).platform_total_amount, 246.90);
  const copyOptions = { template: "copy", title: "Fictional fixed pricing copy", schedule: "same", offer_id: courseJob,
    delivery: false, venue: false, preparation: false, contact: false, materials: false };
  const copyCourse = (action, revision = "null", request = "null") =>
    rpc(admin, `public.copy_training_course(${q(run)},${q(action)},${json(copyOptions)},${revision},${request})`).then(JSON.parse);
  const review = await copyCourse("preview");
  const freshRun = await copyCourse("save", q(review.revision), q(randomUUID()));
  const freshJob = await sql(`select id from public.jobs where course_run_id=${q(freshRun.course_run_id)}`);
  assert.deepEqual(await split(freshJob), [1000, 753.10, 246.90, 123.45]);
  const portable = await rpc(manager, `public.course_json_export(null,null,${q(courseJob)},false,false,false)`).then(JSON.parse);
  assert.equal(portable.offer.pricing.platform_share_per_teaching_day, 123.45);
  assert.equal(portable.offer.pricing.platform_percent, undefined);
  const readPortable = (pack) => rpc(admin, `public.import_course_json(${q(randomUUID())},${q(org)},${json(pack)},false)`).then(JSON.parse);
  const copied = await readPortable(portable);
  assert.deepEqual(await split(copied.job_id), [1000, 753.10, 246.90, 123.45]);
  // Authoring another destination date preserves the exact daily policy
  // and recalculates the fee, while the actual original claim stays intact.
  portable.run.sessions.push({ starts_at: "2042-06-09T08:00:00+02:00", ends_at: "2042-06-09T09:00:00+02:00" });
  const longer = await readPortable(portable);
  assert.deepEqual(await split(longer.job_id), [1000, 629.65, 370.35, 123.45]);
  await assert.rejects(readPortable({ ...portable, offer: { ...portable.offer, pricing: { ...portable.offer.pricing, platform_percent: 25 } } }), /22023/);
  assert.deepEqual(await split(job), [1234.56, 960.30, 274.26, 137.13]);
  console.log("PASS Portable exchange preserves the exact daily fee and calculates the destination teaching days without rewriting the original claim");
  await rpc(manager, `public.set_job_commission(${q(courseJob)},600,1200,null)`);
  assert.deepEqual(await split(courseJob), [1200, 953.10, 246.90, 123.45]);
  await sql(`insert into public.job_sessions(job_id,starts_at,ends_at) values (${q(courseJob)},'2042-06-09T08:00:00+02:00','2042-06-09T09:00:00+02:00')`);
  assert.equal((await policy(manager, courseJob)).platform_total_amount, 370.35);
  await sql(`update public.jobs set status='published' where id=${q(courseJob)}`);
  const report = await rpc(admin, `to_jsonb(row) from public.commission_report(${q(org)}) row where row.job_id=${q(courseJob)}`).then(JSON.parse);
  assert.equal(report.gross_total_amount, 1200);
  assert.equal(report.lecturer_net_total_amount, 829.65);
  assert.equal(report.platform_total_amount, 370.35);
  const jobReport = (who, jobId) => rpc(who, `coalesce(jsonb_agg(row order by claim_id), '[]') from public.job_commission_report(${jobId === null ? "null" : q(jobId)}) row`).then(JSON.parse);
  assert.deepEqual(await jobReport(admin, courseJob), [report]);
  assert.deepEqual(await jobReport(admin, job), await rpc(admin, `jsonb_agg(row order by claim_id) from public.commission_report(null) row where job_id=${q(job)}`).then(JSON.parse));
  assert.deepEqual(await jobReport(admin, randomUUID()), []);
  await assert.rejects(() => jobReport(admin, null), /22023/);
  for (const who of [manager, teacher, company]) await assert.rejects(() => jobReport(who, courseJob), /42501/);
  for (const role of ["anon", "service_role"]) {
    assert.equal(await sql(`select has_function_privilege(${q(role)}, 'public.job_commission_report(uuid)', 'EXECUTE')`), "f");
  }
  assert.equal(await sql("select has_table_privilege('authenticated', 'private.commission_report_rows', 'SELECT')"), "f");
  console.log("PASS Exact job report agrees with the existing offer and accepted ledger and enforces the gross finance boundary");
  const forecast = await rpc(admin, "public.finance_forecast('2042-06-01','2042-07-01','full',1)").then(JSON.parse);
  assert.equal(forecast.months[0].pipeline_lecturer_cost_known, 829.65);
  assert.equal(forecast.months[0].pipeline_margin_known, 370.35);
  assert.equal(forecast.months[0].accepted_margin_known, 274.26);
  await rpc(manager, `public.set_job_commission(${q(courseJob)},600,1200,40)`);
  assert.deepEqual(await split(courseJob), [1200, 720, 480, null]);
  await assert.rejects(rpc(teacher, `public.set_job_commission_daily(${q(courseJob)},650,1300,111.11)`), /42501/);
  await assert.rejects(rpc(manager, `public.set_job_commission_daily(${q(courseJob)},650,1300,null)`), /22023/);
  await assert.rejects(rpc(manager, `public.set_job_commission_daily(${q(courseJob)},650,1300,111.111)`), /22023/);
  const setFixed = () => rpc(manager, `public.set_job_commission_daily(${q(courseJob)},650,1300,111.11)`);
  await setFixed();
  assert.deepEqual(await split(courseJob), [1300, 966.67, 333.33, 111.11]);
  const revised = await sql(`select terms_version from public.jobs where id=${q(courseJob)}`);
  await setFixed();
  assert.equal(await sql(`select terms_version from public.jobs where id=${q(courseJob)}`), revised);
  for (const role of ["anon", "authenticated", "service_role"])
    assert.equal(await sql(`select has_function_privilege(${q(role)}, 'public.set_job_commission_daily(uuid,numeric,numeric,numeric)', 'EXECUTE')`), role === "authenticated" ? "t" : "f");
  const exact = () => rpc(manager, `public.set_job_commission_fixed_total(${q(courseJob)},650,1300,333.32)`);
  await assert.rejects(() => rpc(teacher, `public.set_job_commission_fixed_total(${q(courseJob)},650,1300,333.32)`), /42501/);
  await exact();
  assert.deepEqual(await split(courseJob), [1300, 966.68, 333.32, null]);
  const exactQuote = await sql(`select private.lecturer_job_quote(${q(teacher)},${q(courseJob)})->>'total_amount'`);
  assert.equal(exactQuote, "966.68");
  const exactVersion = await sql(`select terms_version from public.jobs where id=${q(courseJob)}`);
  await exact();
  assert.equal(await sql(`select terms_version from public.jobs where id=${q(courseJob)}`), exactVersion);
  await sql(`delete from public.job_sessions where job_id=${q(courseJob)} and course_session_id is null`);
  const exactPortable = await rpc(manager, `public.course_json_export(null,null,${q(courseJob)},false,false,false)`).then(JSON.parse);
  assert.equal(exactPortable.offer.pricing.platform_share_fixed_total, 333.32);
  assert.equal(exactPortable.offer.pricing.platform_percent, undefined);
  exactPortable.run.sessions = [
    { starts_at: "2042-06-10T08:00:00+02:00", ends_at: "2042-06-10T09:00:00+02:00" },
  ];
  assert.deepEqual(await split((await readPortable(exactPortable)).job_id), [1300, 966.68, 333.32, null]);
  await assert.rejects(readPortable({
    ...exactPortable,
    offer: { ...exactPortable.offer, pricing: { ...exactPortable.offer.pricing, platform_share_per_teaching_day: 150 } },
  }), /22023/);
  await sql(`insert into public.job_sessions(job_id,starts_at,ends_at) values
    (${q(courseJob)},'2042-06-09T08:00:00+02:00','2042-06-09T09:00:00+02:00')`);
  await setFixed();
  assert.deepEqual(await split(courseJob), [1300, 966.67, 333.33, 111.11]);
  const noMargin = await standalone(admin, { ...base, platform_share_per_teaching_day: 0 });
  assert.deepEqual(await split(noMargin), [1234.56, 1234.56, 0, 0]);
  console.log("PASS Owned drafts persist the selected exact rule, support zero, retain it on gross repricing and permit an explicit percent change");

  // The dashboard reuses confirmed ledger amounts and retains currencies with
  // only an open offer, without granting direct access to the finance view.
  await standalone(admin, { ...base, currency: "CHF" });
  const dashboard = await rpc(admin, `coalesce(jsonb_agg(row order by currency), '[]')
    from public.dashboard_financial_summary() row`).then(JSON.parse);
  assert.deepEqual(dashboard.map(({ kind, currency, amount, accepted_gross }) =>
    [kind,currency,amount,accepted_gross]), [["platform","CHF",0,0],["platform","EUR",274.26,1234.56]]);
  for (const who of [manager, teacher, company]) {
    await assert.rejects(() => rpc(who, "* from private.dashboard_platform_financial_summary()"), /42501/);
  }
  for (const role of ["anon", "service_role"]) {
    assert.equal(await sql(`select has_function_privilege(${q(role)},
      'private.dashboard_platform_financial_summary()','EXECUTE')`), "f");
  }
  console.log("PASS Dashboard keeps fixed daily, empty currency and private gross boundaries");

  const { platform_share_per_teaching_day: daily, ...fixedBase } = base;
  const fixedBody = { ...fixedBase, platform_share_fixed_total: 200.01 };
  const fixedRequest = randomUUID();
  const publishedFixed = await standalone(admin, fixedBody, fixedRequest);
  assert.equal(await standalone(admin, fixedBody, fixedRequest), publishedFixed);
  assert.deepEqual(await split(publishedFixed), [1234.56, 1034.55, 200.01, null]);
  assert.equal((await detail(teacher, publishedFixed)).total_amount, 1034.55);
  await assert.rejects(standalone(admin, { ...fixedBody, platform_share_fixed_total: 200.02 }, fixedRequest), /22023/);
  await assert.rejects(standalone(admin, { ...fixedBody, platform_share_per_teaching_day: daily }), /22023/);
  await assert.rejects(standalone(admin, fixedBody, randomUUID(), "25"), /22023/);

  const anotherRun = randomUUID();
  await sql(`insert into public.course_runs(id,template_id,organisation_id,time_zone,delivery_type)
    values (${q(anotherRun)},${q(template)},${q(org)},'Europe/Berlin','online');
    insert into public.course_sessions(course_run_id,starts_at,ends_at)
    select ${q(anotherRun)},starts_at,ends_at from public.course_sessions where course_run_id=${q(run)}`);
  const revision = (await rpc(manager, `public.course_run_job_defaults(${q(anotherRun)})`).then(JSON.parse)).source_revision;
  const linkedRequest = randomUUID();
  const createFixedLinked = (share) => rpc(manager, `public.create_course_run_job(${q(anotherRun)},${json({
    status: "draft", gross_amount: 500, gross_total_amount: 1000, currency: "EUR", rate_unit: "per_day",
    terms: "Fictional fixed linked offer", requires_contract: false, source_revision: revision,
    platform_share_fixed_total: share,
  })},null,${q(linkedRequest)})`);
  const linkedFixed = await createFixedLinked(421.21);
  assert.equal(await createFixedLinked(421.21), linkedFixed);
  assert.deepEqual(await split(linkedFixed), [1000, 578.79, 421.21, null]);
  await assert.rejects(createFixedLinked(421.22), /22023/);
  console.log("PASS Linked and standalone creation persist the exact fixed split and replay the same receipt");
});
