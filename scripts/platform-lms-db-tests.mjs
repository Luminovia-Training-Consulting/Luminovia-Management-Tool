/** Check the internal LMS switch against real native ownership, role and edition boundaries. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("platform_lms", async ({ sql, actor }) => {
  const [
    admin,
    manager,
    company,
    standard,
    template,
    run,
    client,
    document,
    version,
    resource,
    learner,
    learnerMembership,
    lecturer,
    session,
    filledJob,
    openJob,
  ] = Array.from({ length: 16 }, randomUUID);
  await sql(`
    insert into auth.users(id,email) values
      (${q(admin)},'lms-admin@example.invalid'),
      (${q(manager)},'lms-manager@example.invalid'),
      (${q(client)},'lms-client@example.invalid'),
      (${q(learner)},'lms-learner@example.invalid'),
      (${q(lecturer)},'lms-lecturer@example.invalid');
    update auth.users set email_confirmed_at=now() where id=${q(learner)};
    insert into public.user_roles(user_id,role) values
      (${q(admin)},'admin'),(${q(manager)},'management'),(${q(client)},'client'),
      (${q(learner)},'participant'),(${q(lecturer)},'lecturer');
    insert into public.organisations(id,name) values
      (${q(company)},'Fictional Premium company'),(${q(standard)},'Fictional Standard company');
    insert into public.client_organisation_memberships(user_id,organisation_id) values (${q(client)},${q(company)});
    insert into private.company_premium_settings(organisation_id,enabled) values (${q(company)},true);
    insert into public.course_templates(id,title) values (${q(template)},'Fictional course');
    insert into public.course_runs(id,template_id,organisation_id,published)
      values (${q(run)},${q(template)},${q(company)},true);
    insert into private.company_participant_link_requests(id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
      values (${q(learnerMembership)},${q(company)},${q(admin)},${q(randomUUID())},
        (select luminovia_user_id from public.profiles where id=${q(learner)}),${q(learner)},'accepted',now()+interval '1 day');
    insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at,version)
      values (${q(company)},${q(learner)},'active',${q(learnerMembership)},${q(admin)},now(),1);
    insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
      values (${q(run)},${q(learner)},'enrolled',${q(admin)});
    insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
      values (${q(session)},${q(run)},now()+interval '2 days',now()+interval '2 days 1 hour');
    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)
      values (${q(filledJob)},${q(run)},'Fictional filled position','Fictional company','online','filled',100,'EUR','fixed_total',100,'Fictional terms'),
        (${q(openJob)},${q(run)},'Fictional open position','Fictional company','online','published',100,'EUR','fixed_total',100,'Fictional terms');
    insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)
      select job.id,s.id,s.starts_at,s.ends_at from public.course_sessions s
      cross join public.jobs job where s.id=${q(session)} and job.id in (${q(filledJob)},${q(openJob)});
    insert into public.job_claims(job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version)
      values (${q(filledJob)},${q(lecturer)},${q(randomUUID())},100,'EUR','fixed_total',100,'Fictional terms',1);
    insert into public.documents(id, owner_id, uploaded_by, scope, kind, original_name, mime_type, size_bytes, status, client_id)
      values (${q(document)},${q(admin)},${q(admin)},'personal','material','Fictional handout.pdf','application/pdf',20,'clean',${q(randomUUID())});
    insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
      values (${q(version)},${q(document)},${q(admin)},${q(randomUUID())},1,'fixture/handout.pdf','Fictional handout.pdf','application/pdf',20,'clean',${q("c".repeat(64))});
    update public.documents set current_version_id=${q(version)} where id=${q(document)};
    insert into private.course_resources(id,run_id,version_id,audience,category,created_by)
      values (${q(resource)},${q(run)},${q(version)},'staff','material',${q(admin)});
  `);

  const read = async (id, call) =>
    JSON.parse(await actor(id, `select public.${call};`));
  const capability = async () =>
    JSON.parse(
      await sql(
        "begin; set local role anon; select public.installation_capabilities(); commit;",
      ),
    );
  const change = (enabled, version, id = admin) =>
    read(id, `set_platform_lms_enabled(${enabled},${version})`);
  const workspace = (who = admin) =>
    read(who, `course_workspace(${q(run)},'browser')`);
  const material = () =>
    read(admin, `course_document_access('resource',${q(resource)})`);

  assert.equal((await capability()).lms_available, true);
  assert.deepEqual(await read(admin, "platform_lms_settings()"), {
    enabled: true,
    version: 0,
  });
  assert.equal((await workspace()).lms_enabled, true);
  assert.equal((await workspace(learner)).title, "Fictional course");
  const sharedScheduleEditable = () =>
    sql(`select private.shared_linked_schedule_editable(${q(run)})`);
  assert.equal(await sharedScheduleEditable(), "t");
  assert.equal((await material()).id, version);
  const webhook = (version) =>
    sql(
      `select private.company_course_webhook_premium_current(${q(company)},${version})`,
    );
  assert.equal(await webhook(0), "t");
  await assert.rejects(() => change(false, 0, manager), /42501/);
  await assert.rejects(() => read(client, "platform_lms_settings()"), /42501/);
  assert.deepEqual(await change(false, 0), { enabled: false, version: 1 });
  assert.deepEqual(await change(false, 0), { enabled: false, version: 1 });
  await assert.rejects(() => change(true, 0), /40001/);

  const off = await capability();
  assert.equal(off.lms_available, false);
  assert.equal(off.company_premium_switch_available, false);
  assert.equal(off.marketplace_available, true);
  assert.equal(await webhook(0), "f");
  assert.equal(await webhook("null"), "t");
  assert.equal(
    await sql(`select private.standard_lms_read_enabled(${q(standard)})`),
    "f",
  );
  assert.equal(
    await sql(`select private.company_premium_enabled(${q(company)})`),
    "f",
  );
  assert.equal(
    await sql(
      `select enabled and activation from private.company_premium_settings where organisation_id=${q(company)}`,
    ),
    "t",
  );
  assert.equal((await workspace()).title, "Fictional course");
  assert.equal((await workspace()).lms_enabled, false);
  await assert.rejects(() => workspace(learner), /42501/);
  assert.equal(await sharedScheduleEditable(), "t");
  assert.deepEqual((await workspace()).resources, []);
  assert.deepEqual((await workspace()).share_options, []);
  await assert.rejects(material, /42501/);
  await assert.rejects(() => read(admin, "my_course_workspaces()"), /42501/);
  await assert.rejects(
    () => read(admin, "search_course_materials(null,'',null,0)"),
    /42501/,
  );
  await assert.rejects(
    () => read(admin, `course_statistics(${q(run)})`),
    /42501/,
  );
  await assert.rejects(
    () =>
      read(
        admin,
        `save_company_dispatch_class(${q(company)},null,'Class',null)`,
      ),
    /42501/,
  );
  await assert.rejects(
    () =>
      read(
        client,
        `set_company_lms_activation(${q(company)},'activation',false,1)`,
      ),
    /42501/,
  );
  await assert.rejects(
    () =>
      read(
        admin,
        `set_company_premium(${q(company)},false,1,${q(randomUUID())})`,
      ),
    /42501/,
  );
  await assert.rejects(
    () => read(admin, `retained_company_lms(${q(company)})`),
    /42501/,
  );
  await assert.rejects(
    () =>
      read(
        admin,
        `inspect_retained_course_attendance(${q(company)},${q(run)},'Fictional inspection',null,null,null)`,
      ),
    /42501/,
  );
  const directory = await read(admin, `company_class_directory(${q(company)})`);
  assert.deepEqual(directory.classes, []);
  assert.deepEqual(directory.contacts, []);
  const analytics = await read(manager, "learning_analytics_access()");
  assert.equal(analytics.staff, false);
  assert.deepEqual(analytics.organisations, []);

  for (const path of [
    "/rpc/course_assignments",
    "/rpc/course_competencies",
    "/rpc/course_submissions",
    "/rpc/course_evaluations",
    "/rpc/course_content_action",
    "/rpc/course_welcome_content",
    "/rpc/learning_programs",
    "/rpc/learning_analytics_report",
    "/rpc/search_course_materials",
  ]) {
    await assert.rejects(
      () =>
        actor(
          admin,
          `set local request.path=${q(path)}; set local request.method='POST'; select public.require_portal_access();`,
        ),
      /platform_lms_off/,
      path,
    );
  }
  for (const path of [
    "/rpc/installation_capabilities",
    "/rpc/assignment_changes",
    "/rpc/course_workspace",
    "/rpc/finance_summary",
    "/rpc/platform_lms_settings",
  ]) {
    await actor(
      admin,
      `set local request.path=${q(path)}; set local request.method='POST'; select public.require_portal_access();`,
    );
  }

  assert.equal(
    await sql(
      "select count(*) from private.administration_activity where action='platform.lms_changed'",
    ),
    "1",
  );
  assert.deepEqual(await change(true, 1), { enabled: true, version: 2 });
  assert.equal((await workspace(learner)).title, "Fictional course");
  assert.equal((await material()).id, version);
  assert.equal((await capability()).lms_available, true);
  assert.equal(
    await sql(`select private.standard_lms_read_enabled(${q(standard)})`),
    "t",
  );
  assert.equal(
    await sql(
      "select count(*) from private.administration_activity where action='platform.lms_changed'",
    ),
    "2",
  );
  console.log(
    "PASS site switch authorization, revisions, effective tenant access, public capabilities, native LMS routes, retained material and unaffected core",
  );
});

await withTestDatabase("platform_lms_dedicated", async ({ sql }) => {
  const installation = randomUUID();
  await sql(
    `select private.provision_customer_installation(${q(installation)},'customer-self-hosted');`,
  );
  assert.equal(await sql("select private.platform_lms_enabled()"), "t");
  const capability = JSON.parse(
    await sql("select public.installation_capabilities()"),
  );
  assert.equal(capability.installation_id, installation);
  assert.equal(capability.company_premium_switch_available, false);
  assert.equal(capability.licence_status, "unlicensed");
  console.log(
    "PASS dedicated provisioning and licence projection remain independent",
  );
});
