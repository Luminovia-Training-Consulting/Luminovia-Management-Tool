/** Exercise native claims and staff confirmation with fictional agreements and schedules. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";
import { takeoverCompanyFixture, takeoverLecturerFixtures } from "./testing/takeover-fixtures.mjs";

await withTestDatabase("course_takeover", async ({ sql, actor }) => {
  const [
    lecturer,
    companyLecturer,
    manager,
    company,
    unrelated,
    template,
    run,
    companyManualRun,
    direct,
    manualJob,
    companyJob,
    companyManualJob,
    subject,
    secondSubject,
    contract,
    adminJob,
    overlapJob,
  ] = Array.from({ length: 17 }, randomUUID);
  const ids = [lecturer, companyLecturer, manager];
  await sql(`
    insert into auth.users(id,email,email_confirmed_at) values
      ${ids.map((id) => `(${q(id)},${q(id + "@example.invalid")},now())`).join(",")};
    insert into public.user_roles(user_id,role) values
      (${q(lecturer)},'lecturer'),(${q(companyLecturer)},'lecturer'),(${q(manager)},'admin');
    insert into public.organisations(id,name) values
      (${q(company)},'Fictional teaching company'),(${q(unrelated)},'Fictional unrelated company');
    insert into private.company_lecturers(organisation_id,lecturer_id) values
      (${q(company)},${q(companyLecturer)}),(${q(unrelated)},${q(companyLecturer)});
    insert into public.topics(id,label_de,label_en,kind) values
      (${q(subject)},'Fiktives Thema 1','Fictional topic 1','topic'),(${q(secondSubject)},'Fiktives Thema 2','Fictional topic 2','topic');
    insert into public.course_templates(id,title) values (${q(template)},'Fictional course');
    insert into public.course_template_topics(template_id,topic_id) values (${q(template)},${q(secondSubject)});
    insert into public.course_runs(id,template_id,organisation_id,own_lecturers_only,teaching_language)
      values (${q(run)},${q(template)},${q(company)},true,'en'),
        (${q(companyManualRun)},${q(template)},${q(company)},true,'en');
    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms,requires_contract,company_internal)
    values
      (${q(direct)},null,'Direct example','Fictional','online','published',100,'EUR','fixed_total',100,'Terms',false,false),
      (${q(manualJob)},null,'Manual example','Fictional','online','published',100,'EUR','fixed_total',100,'Terms',true,false),
      (${q(companyJob)},${q(run)},'Company example','Fictional','online','published',0,'EUR','fixed_total',0,'Terms',false,true),
      (${q(companyManualJob)},${q(companyManualRun)},'Company manual example','Fictional','online','published',0,'EUR','fixed_total',0,'Terms',false,true);
    insert into public.job_requirements(job_id,topic_id) values
      (${q(direct)},${q(secondSubject)}),(${q(manualJob)},${q(secondSubject)}),
      (${q(companyJob)},${q(subject)}),(${q(companyManualJob)},${q(subject)});
    insert into public.job_sessions(job_id,starts_at,ends_at) values
      (${q(direct)},'2040-01-10 09:00Z','2040-01-10 10:00Z'),
      (${q(companyJob)},'2040-01-11 09:00Z','2040-01-11 10:00Z'),
      (${q(manualJob)},'2040-01-12 09:00Z','2040-01-12 10:00Z'),
      (${q(manualJob)},'2040-01-13 09:00Z','2040-01-13 10:00Z'),
      (${q(companyManualJob)},'2040-01-14 09:00Z','2040-01-14 10:00Z');
    insert into public.lecturer_topics(user_id,topic_id) values
      (${q(lecturer)},${q(subject)}),(${q(companyLecturer)},${q(subject)});
  `);

  const claim = async (who, job, request = randomUUID(), version = 1) =>
    JSON.parse(
      await actor(
        who,
        `select public.claim_job(${q(job)},${q(request)},${version})`,
      ),
    );
  const assign = async (who, job) =>
    JSON.parse(
      await actor(
        manager,
        `select public.manual_assign_job(${q(job)},${q(who)},1,1,${q(randomUUID())})`,
      ),
    );
  const assignWithException = async (who, job, request = randomUUID()) =>
    JSON.parse(
      await actor(
        manager,
        `select public.manual_assign_job_with_exception(${q(job)},${q(who)},1,1,${q(request)})`,
      ),
    );
  const candidateList = async (job) =>
    JSON.parse(
      await actor(
        manager,
        `select public.manual_assignment_candidates(${q(job)})`,
      ),
    );

  // Offers remain visible without the listed expertise. The contract still
  // has to cover the work before either actor can confirm an allocation.
  const detail = JSON.parse(
    await actor(lecturer, `select public.job_detail(${q(direct)})`),
  );
  assert.equal(detail.id, direct);
  const marketplace = JSON.parse(
    await actor(lecturer, "select public.job_discovery()"),
  );
  assert(marketplace.items.some(({ id }) => id === direct));
  assert.equal((await claim(lecturer, direct)).status, "prerequisite_missing");
  assert.equal(
    (await assign(lecturer, manualJob)).status,
    "prerequisite_missing",
  );
  await sql(`insert into public.contracts(user_id,status,effective_from,expires_at,version)
    values (${q(lecturer)},'active','2039-01-01Z','2040-01-09Z',1)`);
  assert.equal((await claim(lecturer, direct)).status, "prerequisite_missing");
  assert.equal(
    (await assign(lecturer, manualJob)).status,
    "prerequisite_missing",
  );
  assert.equal(await sql("select count(*) from public.job_claims"), "0");
  assert.equal(
    await sql("select count(*) from public.assignment_sessions"),
    "0",
  );

  await sql(`insert into public.contracts(id,user_id,status,effective_from,expires_at,version)
    values (${q(contract)},${q(lecturer)},'active','2040-01-09Z','2040-02-01Z',2)`);
  assert.equal((await claim(lecturer, direct)).status, "prerequisite_missing");
  await takeoverLecturerFixtures(sql, [lecturer], { contract: false });
  const request = randomUUID();
  const accepted = await claim(lecturer, direct, request);
  assert.equal(accepted.status, "confirmed");
  assert.equal(
    await sql(
      `select contract_id from public.job_claims where id=${q(accepted.claim_id)}`,
    ),
    contract,
  );
  assert.deepEqual(await claim(lecturer, direct, request), accepted);

  // A conflict on the last session blocks the entire staff allocation.
  await sql(`insert into public.personal_events(user_id,title,starts_at,ends_at)
    values (${q(lecturer)},'Fictional conflict','2040-01-13 09:30Z','2040-01-13 10:30Z')`);
  assert.equal((await assign(lecturer, manualJob)).status, "conflict");
  assert.equal(
    await sql(
      `select count(*) from public.job_claims where job_id=${q(manualJob)}`,
    ),
    "0",
  );
  assert.equal(
    await sql("select count(*) from public.assignment_sessions"),
    "1",
  );
  await sql(`delete from public.personal_events where user_id=${q(lecturer)}`);
  assert.equal(
    (await candidateList(manualJob)).find(({ id }) => id === lecturer)
      ?.eligibility,
    "eligible",
  );
  const manualAccepted = await assign(lecturer, manualJob);
  assert.equal(manualAccepted.status, "confirmed");
  assert.equal(
    await sql(
      `select contract_id from public.job_claims where id=${q(manualAccepted.claim_id)}`,
    ),
    contract,
  );
  assert.equal(
    await sql(
      `select count(*) from public.assignment_sessions where claim_id=${q(manualAccepted.claim_id)}`,
    ),
    "2",
  );

  // A company file cannot replace the lecturer's own agreement and CV.
  // A cleared CV and a personal agreement are enough without topic matching.
  await takeoverCompanyFixture(sql, manager, unrelated);
  await sql(`insert into public.contracts(user_id,status,effective_from,version)
    values (${q(companyLecturer)},'active','2039-01-01Z',1)`);
  assert.equal(
    (await claim(companyLecturer, companyJob)).status,
    "prerequisite_missing",
  );
  assert.equal(
    (await assign(companyLecturer, companyManualJob)).status,
    "prerequisite_missing",
  );
  await sql(
    `update public.contracts set status='expired' where user_id=${q(companyLecturer)}`,
  );
  await takeoverCompanyFixture(sql, manager, company);
  assert.equal(
    (await candidateList(companyManualJob)).find(({ id }) => id === lecturer)
      ?.eligibility,
    "not_eligible",
  );
  assert.equal(
    (await assignWithException(lecturer, companyManualJob)).status,
    "not_eligible",
  );
  assert.equal(
    await sql(
      `select count(*) from public.job_claims where job_id=${q(companyManualJob)}`,
    ),
    "0",
  );
  assert.equal((await claim(companyLecturer, companyJob)).status, "prerequisite_missing");
  await takeoverLecturerFixtures(sql, [companyLecturer], { contract: false });
  await sql(`update public.contracts set status='active' where user_id=${q(companyLecturer)}`);
  for (const companyAccepted of [
    await claim(companyLecturer, companyJob),
    await assign(companyLecturer, companyManualJob),
  ]) {
    assert.equal(companyAccepted.status, "confirmed");
    assert.equal(
      await sql(
        `select (contract_id is null)::text from public.job_claims where id=${q(companyAccepted.claim_id)}`,
      ),
      "false",
    );
  }
  assert.equal(
    await sql("select count(*) from public.assignment_sessions"),
    "5",
  );
  await sql(`
    insert into public.jobs(id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms,requires_contract)
    values
      (${q(adminJob)},'Administrator example','Fictional','online','published',160,'EUR','fixed_total',160,'Terms',true),
      (${q(overlapJob)},'Overlapping example','Fictional','online','published',160,'EUR','fixed_total',160,'Terms',true);
    insert into public.job_requirements(job_id,topic_id) values (${q(adminJob)},${q(subject)});
    insert into public.job_sessions(job_id,starts_at,ends_at) values
      (${q(adminJob)},'2040-02-10 09:00Z','2040-02-10 10:00Z'),
      (${q(adminJob)},'2040-02-11 09:00Z','2040-02-11 10:00Z'),
      (${q(overlapJob)},'2040-02-10 09:30Z','2040-02-10 10:30Z');
    insert into private.job_commission_offers(job_id,organisation_id,gross_amount,gross_total_amount,
      platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,
      pricing_mode,regular_percent,senior_percent,policy_version)
      values (${q(adminJob)},${q(company)},160,160,75,120,40,40,'EUR','role_split',25,60,1);
    insert into public.personal_events(user_id,title,starts_at,ends_at)
      values (${q(manager)},'Fictional private event','2040-02-11 09:30Z','2040-02-11 10:30Z');
  `);

  // The administrator's consent uses the same personal quote and revision as
  // the public detail. A conflict on even the last day prevents all writes.
  const adminQuote = JSON.parse(
    await actor(manager, `select public.job_detail(${q(adminJob)})`),
  );
  assert.equal(adminQuote.total_amount, 40);
  assert.equal((await claim(manager, adminJob)).status, "terms_changed");
  const adminAccept = (key) =>
    claim(manager, adminJob, key, adminQuote.terms_version);
  assert.equal((await adminAccept()).status, "conflict");
  assert.equal(
    await sql(
      `select count(*) from public.job_claims where job_id=${q(adminJob)}`,
    ),
    "0",
  );
  await sql(`delete from public.personal_events where user_id=${q(manager)}`);
  const adminKey = randomUUID();
  const adminReceipt = await adminAccept(adminKey);
  assert.equal(adminReceipt.status, "confirmed");
  assert.deepEqual(await adminAccept(adminKey), adminReceipt);
  assert.equal(
    await sql(
      `select (contract_id is null and total_amount=40) from public.job_claims where id=${q(adminReceipt.claim_id)}`,
    ),
    "t",
  );
  assert.equal(
    await actor(
      manager,
      `select count(*) from public.assignment_sessions where claim_id=${q(adminReceipt.claim_id)}`,
    ),
    "2",
  );
  const assignedJobs = `array[${q(direct)}::uuid,${q(adminJob)}::uuid]`;
  for (const projection of [
    "assignment_job_titles",
    "assignment_calendar_metadata",
  ]) {
    const ownAssignments = JSON.parse(
      await actor(manager, `select public.${projection}(${assignedJobs})`),
    );
    assert.deepEqual(
      ownAssignments.map(({ id }) => id),
      [adminJob],
    );
  }
  assert.equal((await claim(manager, overlapJob)).status, "conflict");
  assert.equal((await claim(manager, companyJob)).status, "not_eligible");

  // Staff can allocate an unpublished course order without exposing it.
  // Waiving a single allocation does not grant an account exemption.
  const [
    unqualified,
    privateDraft,
    conflictedDraft,
    privateRun,
    conflictedRun,
  ] = Array.from({ length: 5 }, randomUUID);
  await sql(`
    insert into auth.users(id,email,email_confirmed_at)
      values (${q(unqualified)}, ${q(unqualified + "@example.invalid")}, now());
    insert into public.user_roles(user_id,role) values (${q(unqualified)},'lecturer');
    insert into public.course_runs(id,template_id)
    values (${q(privateRun)},${q(template)}),(${q(conflictedRun)},${q(template)});
    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms,requires_contract)
    values
      (${q(privateDraft)},${q(privateRun)},'Fictional private order','Fictional','online','draft',100,'EUR','fixed_total',100,'Terms',true),
      (${q(conflictedDraft)},${q(conflictedRun)},'Fictional conflicting order','Fictional','online','draft',100,'EUR','fixed_total',100,'Terms',true);
    insert into public.job_sessions(job_id,starts_at,ends_at) values
      (${q(privateDraft)},'2040-03-10 09:00Z','2040-03-10 10:00Z'),
      (${q(conflictedDraft)},'2040-03-10 09:30Z','2040-03-10 10:30Z');
  `);
  assert.equal(
    (await candidateList(privateDraft)).find(({ id }) => id === unqualified)
      ?.eligibility,
    "exception_available",
  );
  const allocationRequest = randomUUID();
  const allocated = await assignWithException(
    unqualified,
    privateDraft,
    allocationRequest,
  );
  assert.equal(allocated.status, "confirmed");
  assert.deepEqual(
    await assignWithException(unqualified, privateDraft, allocationRequest),
    allocated,
  );
  assert.equal(
    await sql(`select status from public.jobs where id=${q(privateDraft)}`),
    "draft",
  );
  assert.equal(
    await sql(
      `select count(*) from private.staff_assignment_requirement_overrides where claim_id=${q(allocated.claim_id)}`,
    ),
    "1",
  );
  assert.equal(
    await actor(
      manager,
      `select public.takeover_exemption('lecturer',${q(unqualified)})`,
    ),
    "f",
  );
  const existingOrder = JSON.parse(
    await actor(unqualified, `select public.job_detail(${q(privateDraft)})`),
  );
  assert.equal(existingOrder.id, privateDraft);
  const existingCalendar = JSON.parse(
    await actor(
      unqualified,
      `select public.assignment_calendar_metadata(array[${q(privateDraft)}::uuid])`,
    ),
  );
  assert.deepEqual(existingCalendar.map(({ id }) => id), [privateDraft]);
  await assert.rejects(
    () => actor(lecturer, `select public.job_detail(${q(privateDraft)})`),
    /42501|insufficient_privilege/,
  );
  await assert.rejects(() =>
    actor(
      unqualified,
      `select public.set_takeover_exemption('lecturer',${q(unqualified)},true,false)`,
    ),
  );
  assert.equal(
    (await assignWithException(unqualified, conflictedDraft)).status,
    "conflict",
  );
  assert.equal(
    await actor(
      manager,
      `select public.set_takeover_exemption('lecturer',${q(unqualified)},true,false)`,
    ),
    "t",
  );
  assert.equal(
    await actor(
      manager,
      `select public.takeover_exemption('lecturer',${q(unqualified)})`,
    ),
    "t",
  );
  assert.equal(
    (await candidateList(conflictedDraft)).find(({ id }) => id === unqualified)
      ?.eligibility,
    "conflict",
  );
  assert.equal(
    await actor(
      manager,
      `select public.set_takeover_exemption('organisation',${q(company)},true,false)`,
    ),
    "t",
  );

  // Senior-only accounts follow the same gates without a second lecturer
  // role, matching profile, document acknowledgement or manual exception.
  const [senior, seniorOffer, seniorManual] = Array.from(
    { length: 3 },
    randomUUID,
  );
  await sql(`
    insert into auth.users(id,email,email_confirmed_at)
      values (${q(senior)},${q(senior + "@example.invalid")},now());
    insert into public.user_roles(user_id,role) values (${q(senior)},'senior_lecturer');
    insert into public.jobs(id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms,requires_contract)
      values (${q(seniorOffer)},'Senior offer','Fictional','online','published',100,'EUR','fixed_total',100,'Terms',true),
             (${q(seniorManual)},'Senior assignment','Fictional','online','published',100,'EUR','fixed_total',100,'Terms',true);
    insert into public.job_sessions(job_id,starts_at,ends_at) values
      (${q(seniorOffer)},'2040-04-10 09:00Z','2040-04-10 10:00Z'),
      (${q(seniorManual)},'2040-04-10 10:00Z','2040-04-10 11:00Z');
    insert into public.job_requirements(job_id,topic_id) values
      (${q(seniorOffer)},${q(subject)}),(${q(seniorManual)},${q(subject)});
  `);
  await takeoverLecturerFixtures(sql, [senior], { contract: false });
  assert.equal(
    (await claim(senior, seniorOffer)).status,
    "prerequisite_missing",
  );
  assert.equal(
    (await assign(senior, seniorManual)).status,
    "prerequisite_missing",
  );
  await sql(`insert into public.contracts(user_id,status,effective_from,version)
    values (${q(senior)},'active','2039-01-01Z',1)`);
  assert.equal((await claim(senior, seniorOffer)).status, "confirmed");
  assert.equal(
    (await candidateList(seniorManual)).find(({ id }) => id === senior)
      ?.eligibility,
    "eligible",
  );
  assert.equal((await assign(senior, seniorManual)).status, "confirmed");

  const additional = Array.from({ length: 12 }, randomUUID);
  await sql(`insert into public.jobs(id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms,requires_contract)
    values ${additional.map((id) => `(${q(id)},'Fictional additional assignment','Fictional','online','published',100,'EUR','fixed_total',100,'Terms',true)`).join(",")};
    insert into public.job_sessions(job_id,starts_at,ends_at) values ${additional.map((id,i) =>
      `(${q(id)},'2040-01-${15+i} 09:00Z','2040-01-${15+i} 10:00Z')`).join(",")}`);
  for (const id of additional) assert.equal((await claim(lecturer,id)).status, "confirmed");

  console.log(
    "PASS lecturer and senior lecturer contracts, cleared CVs, 12 additional claims, staff allocation, calendar conflicts and idempotency",
  );
});
