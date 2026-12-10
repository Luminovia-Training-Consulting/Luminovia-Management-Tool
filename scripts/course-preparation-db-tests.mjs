/** Exercise date-based readiness, exact company access and the personal admin waiver. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("course_preparation", async ({ sql, actor }) => {
  const [
    admin,
    staff,
    teacher,
    client,
    foreignClient,
    company,
    foreignCompany,
    run,
    template,
    job,
    topic,
    first,
    second,
  ] = Array.from({ length: 13 }, randomUUID);
  const accounts = [admin, staff, teacher, client, foreignClient];
  await sql(`
    insert into auth.users(id,email,email_confirmed_at) values
    ${accounts.map((id) => `(${q(id)},${q(id + "@example.invalid")},now())`).join(",")};
    insert into public.user_roles(user_id,role) values
      (${q(admin)},'admin'),(${q(admin)},'lecturer'),(${q(staff)},'management'),
      (${q(teacher)},'lecturer'),(${q(client)},'client'),(${q(foreignClient)},'client');
    insert into public.organisations(id,name) values (${q(company)},'Fixture company'),(${q(foreignCompany)},'Foreign company');
    insert into public.client_organisation_memberships(user_id,organisation_id)
      values (${q(client)},${q(company)}),(${q(foreignClient)},${q(foreignCompany)});
    insert into private.company_premium_settings(organisation_id,enabled) values (${q(company)},true);
    insert into public.topics(id,label_de,label_en,kind) values (${q(topic)},'Fiktive Expertise','Fictional expertise','topic');
    insert into public.course_templates(id,title) values (${q(template)},'Fixture training');
    insert into public.course_runs(id,template_id,organisation_id,delivery_type,time_zone,venue)
      values (${q(run)},${q(template)},${q(company)},'online','Australia/Brisbane','https://legacy.example.invalid/join');
    insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
      values (${q(first)},${q(run)},'2040-01-01T23:00Z','2040-01-02T01:00Z'),
        (${q(second)},${q(run)},'2040-01-03T23:00Z','2040-01-04T01:00Z');
    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms,requires_contract)
      values (${q(job)},${q(run)},'Fixture offer','Fixture company','online','published',100,'EUR','fixed_total',100,'Terms',true);
    insert into public.job_requirements(job_id,topic_id) values (${q(job)},${q(topic)});
    insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)
      select ${q(job)},id,starts_at,ends_at from public.course_sessions where course_run_id=${q(run)};
  `);
  const call = (who, expression) =>
    actor(who, `select to_jsonb(public.${expression})::text`).then(JSON.parse);
  const readiness = (who) =>
    call(who, `course_readiness(${q(run)})`).then(([course]) => course);
  const check = (course, code) =>
    course.checks.find((item) => item.code === code);
  const claim = (who) => call(who, `claim_job(${q(job)},${q(randomUUID())},1)`);
  assert.equal((await claim(teacher)).status, "prerequisite_missing");
  assert.equal((await claim(admin)).status, "confirmed");

  const state = await readiness(staff);
  assert.deepEqual(
    state.checks.map(({ code }) => code),
    ["exam", "teaching_outline", "delivery", "instructions", "sessions", "contact", "access"],
  );
  assert.equal(check(state, "delivery").responsible, "company");
  assert.equal(check(state, "exam").complete, false);
  assert.equal(state.exam_decision.state, "undecided");
  assert.equal(state.exam_preparation, undefined);
  assert.equal(check(state, "sessions").complete, false);
  assert.equal(check(state, "contact").complete, false);
  const ownCompany = await readiness(client);
  assert.deepEqual(
    ownCompany.checks.map(({ code }) => code),
    ["delivery", "contact"],
  );
  assert.deepEqual(ownCompany.lecturers, []);
  assert.equal(ownCompany.teaching_outlines, undefined);
  assert.equal(ownCompany.exam_decision, undefined);
  assert.equal(ownCompany.settings.instructions, "");
  await assert.rejects(readiness(foreignClient), /42501/);
  const companyContact = randomUUID();
  await sql(`insert into public.organisation_contacts(id,organisation_id,name,email,phone)
    values (${q(companyContact)},${q(company)},'Fictional support','missing-at','++123')`);
  // Explicit choices without a reachable channel may display by name but do
  // not complete the shared contact check for management or for the company.
  await call(
    staff,
    `save_company_dispatch_settings(${q(company)},${q(companyContact)})`,
  );
  assert.equal(check(await readiness(staff), "contact").complete, false);
  assert.equal(check(await readiness(client), "contact").complete, false);
  await sql(
    `update public.organisation_contacts set phone='+49 (30) 123456' where id=${q(companyContact)}`,
  );
  assert.equal(check(await readiness(staff), "contact").complete, true);
  assert.equal(check(await readiness(client), "contact").complete, true);
  const access = (await readiness(admin)).access_checks[0];
  const confirmAccess = (who, key, prepared = true) =>
    call(who, `set_course_access_prepared(${q(run)},${q(key)},${prepared})`);
  await assert.rejects(confirmAccess(teacher, access.access_key), /42501/);
  await assert.rejects(confirmAccess(admin, "0".repeat(32)), /PT409/);
  assert.equal(await confirmAccess(admin, access.access_key), run);
  assert.equal(check(await readiness(staff), "access").complete, true);
  const planning = await call(staff, `course_start_planning(${q(run)})`);
  assert.equal(
    planning.items[0].responsible,
    state.prepared_days[0].display_name,
  );
  assert.equal(check(state, "instructions").complete, false);
  assert.deepEqual(
    state.prepared_days.map(({ day }) => day),
    ["2040-01-02", "2040-01-04"],
  );

  const [day, next] = state.prepared_days;
  const confirm = (who, date, fingerprint = date.schedule_key) =>
    call(
      who,
      `mark_course_day_prepared(${q(run)},${q(date.day)},${q(fingerprint)})`,
    );
  await assert.rejects(confirm(teacher, day), /42501/);
  await assert.rejects(confirm(admin, day, "a".repeat(32)), /PT409/);
  assert.equal(await confirm(admin, day), day.day);
  assert.equal(await confirm(admin, day), day.day);
  assert.equal(check(await readiness(staff), "instructions").complete, false);
  assert.equal(await confirm(admin, next), next.day);
  assert.equal(check(await readiness(staff), "instructions").complete, true);
  await sql(`update public.assignment_sessions set ends_at=ends_at+interval '5 minutes'
    where claim_id in (select id from public.job_claims where job_id=${q(job)})
      and starts_at='2040-01-01T23:00Z';`);
  const revised = await readiness(staff);
  assert.deepEqual(
    revised.prepared_days.map(({ prepared }) => prepared),
    [false, true],
  );
  await assert.rejects(confirm(admin, day), /PT409/);
  assert.equal(await confirm(admin, revised.prepared_days[0]), day.day);
  assert.equal(check(await readiness(staff), "access").complete, false);
  await assert.rejects(confirmAccess(admin, access.access_key), /PT409/);
  const reviewedAccess = (await readiness(admin)).access_checks[0];
  assert.equal(await confirmAccess(admin, reviewedAccess.access_key), run);
  assert.equal(
    await confirmAccess(admin, reviewedAccess.access_key, false),
    run,
  );
  assert.equal(check(await readiness(staff), "access").complete, false);

  // Reconfirmed identical decisions remain idempotent in the management Log.
  await confirmAccess(admin, reviewedAccess.access_key, false);
  const preparationLog = await call(staff, "admin_audit_events()");
  const logForCourse = preparationLog.items.filter((item) => item.resource_id === run);
  assert.equal(logForCourse.filter((item) => item.action === "course.preparation.day_confirmed").length, 3);
  assert.equal(logForCourse.filter((item) => item.action === "course.preparation.access_confirmed").length, 2);
  assert.equal(logForCourse.filter((item) => item.action === "course.preparation.access_reopened").length, 1);
  assert.ok(!JSON.stringify(logForCourse).includes(reviewedAccess.access_key));
  await assert.rejects(call(client, "admin_audit_events()"), /42501/);

  const settings = {
    materials_required: false,
    customer_required: true,
    contact_required: true,
    agreement_required: true,
    instructions_required: false,
    instructions: "",
    meeting_url: "",
    preparation_deadline: null,
  };
  const saveMaterials = (who) =>
    call(
      who,
      `save_readiness_settings(${q(run)},
    ${q(JSON.stringify(settings))}::jsonb,0,${q(randomUUID())})`,
    );
  await assert.rejects(saveMaterials(client), /42501/);
  await saveMaterials(staff);
  assert.equal(check(await readiness(staff), "materials"), undefined);
  const noExam = (who, version) =>
    call(who, `confirm_course_without_exam(${q(run)},${version})`);
  for (const unauthorised of [teacher, client, foreignClient]) {
    await assert.rejects(noExam(unauthorised, 0), /42501/);
  }
  assert.equal(await noExam(admin, 0), 1);
  assert.equal(await noExam(admin, 0), 1);
  assert.equal((await readiness(staff)).exam_decision.state, "none");
  assert.equal(check(await readiness(staff), "exam").complete, true);
  await sql(`update private.course_exam_settings set required=true,version=2 where run_id=${q(run)}`);
  assert.equal((await readiness(staff)).exam_decision.state, "required");
  assert.equal(check(await readiness(staff), "exam").complete, false);
  await assert.rejects(noExam(staff, 2), /PT409/);
  assert.equal(await call(admin, `mark_course_exam_prepared(${q(run)},2)`), 2);
  assert.equal(check(await readiness(staff), "exam").complete, false);
  await sql(`insert into private.course_timed_exams(run_id,title,visible_from,starts_at,ends_at,pass_percent)
    values (${q(run)},'Fictional exam',now(),now()+interval '1 hour',now()+interval '2 hours',50)`);
  assert.equal((await readiness(staff)).exam_decision.state, "prepared");
  assert.equal(check(await readiness(staff), "exam").complete, true);
  await sql(`delete from private.course_timed_exams where run_id=${q(run)};
    update private.course_exam_settings set required=false,version=3 where run_id=${q(run)}`);
  assert.equal((await readiness(staff)).exam_decision.state, "undecided");
  await assert.rejects(noExam(staff, 1), /PT409/);
  assert.equal(await noExam(staff, 3), 4);

  const saveCompanyPlatform = (who, version) =>
    call(who, `set_course_company_platform(${q(run)},${version})`);
  await assert.rejects(saveCompanyPlatform(foreignClient, 0), /42501/);
  const selected = await saveCompanyPlatform(client, 0);
  assert.deepEqual(selected, {
    url: null,
    version: 1,
    can_edit: true,
    company_platform: true,
  });
  const workspace = await call(client, `course_workspace(${q(run)})`);
  assert.equal(workspace.meeting_link.company_platform, true);
  const ownPlatform = await readiness(staff);
  assert.equal(ownPlatform.company_platform, true);
  assert.equal(ownPlatform.meeting_url, "");
  assert.equal(check(ownPlatform, "delivery").complete, true);
  await assert.rejects(saveCompanyPlatform(client, 0), /PT409/);
  await call(
    staff,
    `set_course_meeting_link(${q(run)},'https://example.invalid/join',1)`,
  );
  assert.equal((await readiness(staff)).company_platform, false);
  console.log(
    "PASS personal admin waiver, daily actor-scoped readiness, and versioned same-company meeting mode",
  );
});
