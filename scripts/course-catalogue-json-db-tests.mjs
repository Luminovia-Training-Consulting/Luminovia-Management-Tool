/** Native catalogue JSON commands preserve reviewed fields and existing domain authority. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("catalogue_json", async ({ sql, actor }) => {
  const [
    admin,
    manager,
    lecturer,
    client,
    org,
    otherOrg,
    template,
    run,
    session,
    historicTopic,
    activeTopic,
  ] = Array.from({ length: 11 }, () => randomUUID());
  await sql(`
    insert into auth.users(id) values (${q(admin)}),(${q(manager)}),(${q(lecturer)}),(${q(client)});
    insert into public.user_roles(user_id,role) values
      (${q(admin)},'admin'),(${q(manager)},'management'),(${q(lecturer)},'lecturer'),(${q(client)},'client');
    insert into public.organisations(id,name) values (${q(org)},'Fictional JSON company'),(${q(otherOrg)},'Fictional comparison company');
    insert into public.client_organisation_memberships(user_id,organisation_id) values (${q(client)},${q(org)});
    insert into public.topics(id,kind,label_de,label_en) values
      (${q(historicTopic)},'topic','Fiktives Altthema JSON','Fictional historic JSON topic'),
      (${q(activeTopic)},'topic','Fiktives aktuelles Thema JSON','Fictional active JSON topic');
    insert into public.course_templates(id,title,description,syllabus) values
      (${q(template)},'Fictional JSON course','Existing description','Existing syllabus');
    insert into public.course_template_topics(template_id,topic_id) values (${q(template)},${q(historicTopic)});
    update public.topics set archived_at=clock_timestamp() where id=${q(historicTopic)};
    insert into public.course_runs(id,template_id,organisation_id,time_zone,published,venue)
      values (${q(run)},${q(template)},${q(org)},'Australia/Brisbane',false,'Fictional online venue');
    insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values
      (${q(session)},${q(run)},'2042-06-07 09:00+10','2042-06-07 12:00+10');
  `);
  const rpc = (who, name, args) =>
    actor(
      who,
      `
    set local request.path = ${q(`/rpc/${name}`)};
    set local request.method = 'POST';
    select public.require_portal_access();
    select public.${name}(${args})
  `,
    ).then(JSON.parse);
  const read = (kind, id, who = manager) =>
    rpc(who, "course_catalogue_json_read", `${q(kind)},${q(id)}`);
  const apply = (current, patch, request = randomUUID(), who = manager) =>
    rpc(
      who,
      "course_catalogue_json_apply",
      `${q(current.kind)},${q(current.id)},${q(current.revision)},${q(JSON.stringify(patch))}::jsonb,${q(request)}`,
    );

  await assert.rejects(() => read("company", org, client), /42501/);
  await assert.rejects(
    () => read("course_template", template, lecturer),
    /42501/,
  );
  const company = await read("company", org);
  const request = randomUUID();
  const companyPatch = {
    city: "Fictional city",
    assignment_customer_visibility: { mode: "scheduled", lead_hours: 72 },
  };
  const updatedCompany = await apply(company, companyPatch, request);
  assert.equal(
    updatedCompany.values.name,
    company.values.name,
    "partial patch retains omitted company values",
  );
  assert.equal(updatedCompany.values.city, "Fictional city");
  assert.deepEqual(
    updatedCompany.values.assignment_customer_visibility,
    companyPatch.assignment_customer_visibility,
  );
  assert.deepEqual(await apply(company, companyPatch, request), updatedCompany);
  await assert.rejects(
    () => apply(company, { city: "Different request contents" }, request),
    /PT409/,
  );
  await assert.rejects(() => apply(company, { name: "Stale edit" }), /PT409/);
  await assert.rejects(
    () => apply(updatedCompany, { archived: "true" }),
    /22023/,
  );
  await assert.rejects(
    () =>
      apply(updatedCompany, {
        time_zone: "Not/AZone",
        assignment_customer_visibility: {
          mode: "on_confirmation",
          lead_hours: 10,
        },
      }),
    /22023|23514/,
  );
  assert.deepEqual(
    await read("company", org),
    updatedCompany,
    "earlier settings change rolled back with invalid company fields",
  );
  assert.equal((await read("company", otherOrg)).values.city, "");

  const standard = await read("company_lms", org);
  assert.equal(standard.values.entitled, false);
  assert.deepEqual(standard.editable, ["entitled", "delegated"]);
  await assert.rejects(
    () => apply(standard, { entitled: true }, randomUUID(), client),
    /42501/,
  );
  assert.deepEqual(
    (await read("company_lms", org, admin)).editable,
    standard.editable,
  );
  assert.equal((await apply(standard, { entitled: true })).values.active, true);
  const entitled = await read("company_lms", org);
  const paused = await apply(entitled, { delegated: true, active: false });
  assert.deepEqual(paused.values, {
    entitled: true,
    delegated: true,
    active: false,
  });
  await assert.rejects(
    () => apply(paused, { active: true }, randomUUID(), client),
    /42501/,
  );
  const reactivated = await apply(paused, { active: true });
  assert.equal(reactivated.values.active, true);
  const activeAsAdmin = await read("company_lms", org, admin);
  await assert.rejects(
    () =>
      apply(
        activeAsAdmin,
        { entitled: false, active: true },
        randomUUID(),
        admin,
      ),
    /22023/,
  );

  const profile = await read("lecturer", lecturer);
  const updatedProfile = await apply(profile, {
    display_name: "Fictional lecturer",
    locale: "en",
    expertise_topic_ids: [activeTopic],
  });
  assert.equal(updatedProfile.values.display_name, "Fictional lecturer");
  assert.deepEqual(updatedProfile.values.expertise_topic_ids, [activeTopic]);
  assert.equal(updatedProfile.values.time_zone, profile.values.time_zone);
  await assert.rejects(
    () => apply(updatedProfile, { roles: ["admin"] }),
    /42501/,
  );
  await sql(
    `update public.lecturer_topics set verified=true where user_id=${q(lecturer)} and topic_id=${q(activeTopic)}`,
  );
  await assert.rejects(
    () => apply(updatedProfile, { display_name: "Stale lecturer edit" }),
    /PT409/,
  );
  const verified = await read("lecturer", lecturer);
  await assert.rejects(
    () =>
      apply(verified, {
        display_name: "Rolled back lecturer edit",
        expertise_topic_ids: [],
      }),
    /PT409/,
  );
  assert.deepEqual(await read("lecturer", lecturer), verified);

  const content = await read("course_template", template);
  const pricing = { amount: 520, currency: "EUR", rate_unit: "per_day" };
  const updatedContent = await apply(content, {
    title: "Retitled JSON course",
    planning_budget: pricing,
    exam_required: true,
  });
  assert.deepEqual(
    updatedContent.values.topic_ids,
    [historicTopic],
    "historical taxonomy links survive unrelated edits",
  );
  assert.equal(updatedContent.values.syllabus, content.values.syllabus);
  assert.deepEqual(updatedContent.values.planning_budget, pricing);
  const contentText = await apply(updatedContent, {
    description: "Updated content and preserved planning budget",
  });
  assert.deepEqual(contentText.values.planning_budget, pricing);
  assert.equal(
    (await apply(contentText, { planning_budget: null })).values
      .planning_budget,
    null,
  );

  const oldRun = await read("course_run", run);
  const revised = await apply(oldRun, {
    teaching_language: "de",
    exam_required: true,
  });
  assert.equal(revised.values.exam_required, true);
  assert.equal(revised.values.teaching_language, "de");
  assert.equal(revised.values.published, false);
  assert.equal(
    await sql(
      `select id from public.course_sessions where course_run_id=${q(run)}`,
    ),
    session,
  );
  assert.equal(
    new Date(revised.values.sessions[0].starts_at).toISOString(),
    "2042-06-06T23:00:00.000Z",
  );
  await assert.rejects(() => apply(revised, { published: true }), /42501/);
  await assert.rejects(
    () =>
      apply(revised, {
        sessions: [
          { starts_at: "2042-06-07T09:00:00", ends_at: "2042-06-07T12:00:00" },
        ],
      }),
    /22023/,
  );

  // Use the ordinary creator for the linked offer rather than writing its
  // schedule or price ledger directly. Both course and job must change with
  // the existing lifecycle RPC when the reviewed proposal remains editable.
  const initialSlots = [
    {
      starts_at: "2042-06-09T15:00:00+10:00",
      ends_at: "2042-06-09T17:00:00+10:00",
    },
  ];
  const linkedDraft = {
    format: "luminovia.course",
    version: 1,
    course: { title: "Linked catalogue JSON schedule" },
    run: {
      time_zone: "Australia/Brisbane",
      delivery_type: "online",
      sessions: initialSlots,
    },
    offer: {
      linked_course: true,
      audience: "marketplace",
      terms: "Fictional offer terms",
      pricing: {
        basis: "gross",
        amount: 500,
        total_amount: 500,
        currency: "EUR",
        rate_unit: "fixed_total",
        platform_percent: 50,
      },
    },
  };
  const linked = await rpc(
    admin,
    "import_course_json",
    `${q(randomUUID())},${q(org)},${q(JSON.stringify(linkedDraft))}::jsonb,false`,
  );
  const currentLinked = await read("course_run", linked.course_run_id, admin);
  const revisedSlots = [
    {
      starts_at: "2042-06-10T10:00:00+10:00",
      ends_at: "2042-06-10T12:00:00+10:00",
    },
  ];
  const revisedLinked = await apply(
    currentLinked,
    { sessions: revisedSlots },
    randomUUID(),
    admin,
  );
  assert.equal(
    new Date(revisedLinked.values.sessions[0].starts_at).toISOString(),
    "2042-06-10T00:00:00.000Z",
  );
  assert.equal(
    await sql(`select status from public.jobs where id=${q(linked.job_id)}`),
    "draft",
  );
  assert.equal(
    await sql(`select count(*)
    from public.job_sessions job join public.course_sessions course on course.id=job.course_session_id
    where job.job_id=${q(linked.job_id)} and course.starts_at='2042-06-10T00:00:00Z' and job.starts_at=course.starts_at`),
    "1",
  );

  assert.equal(
    await sql(
      "select has_function_privilege('anon','public.course_catalogue_json_read(text,uuid)','execute')",
    ),
    "f",
  );
  assert.equal(
    await sql(
      "select has_function_privilege('service_role','public.course_catalogue_json_apply(text,uuid,text,jsonb,uuid)','execute')",
    ),
    "f",
  );
});
