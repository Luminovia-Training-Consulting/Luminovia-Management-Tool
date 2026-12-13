/** Exercise company JSON and spreadsheet intake and native draft boundaries on isolated PostgreSQL. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";
import { takeoverCompanyFixture } from "./testing/takeover-fixtures.mjs";

await withTestDatabase("company_course_json", async ({ actor, sql }) => {
  const [customer, foreign, admin, learner, company, otherCompany] = Array.from(
    { length: 6 },
    () => randomUUID(),
  );
  const topicId = randomUUID();
  const topic = {
    kind: "topic",
    label_de: "Fiktives Exportthema",
    label_en: "Fictional export topic",
  };
  await sql(`
    insert into auth.users(id) values (${q(customer)}),(${q(foreign)}),(${q(admin)}),(${q(learner)});
    insert into public.user_roles(user_id,role) values
      (${q(customer)},'client'),(${q(foreign)},'client'),(${q(admin)},'admin'),(${q(learner)},'participant');
    insert into public.organisations(id,name) values (${q(company)},'Fictional JSON company'),(${q(otherCompany)},'Fictional second company');
    insert into public.client_organisation_memberships(user_id,organisation_id)
      values (${q(customer)},${q(company)}),(${q(foreign)},${q(otherCompany)});
    insert into public.topics(id,kind,label_de,label_en)
      values (${q(topicId)},${q(topic.kind)},${q(topic.label_de)},${q(topic.label_en)});
  `);
  await takeoverCompanyFixture(sql, admin, company);
  await takeoverCompanyFixture(sql, admin, otherCompany);
  const rpc = (who, name, args) =>
    actor(
      who,
      `
    set local request.path = ${q(`/rpc/${name}`)};
    set local request.method = 'POST';
    select public.require_portal_access();
    select to_jsonb(public.${name}(${args}))
  `,
    ).then((value) => JSON.parse(value || "null"));
  const save = (who, org, payload, request = randomUUID()) =>
    rpc(
      who,
      "company_import_course_json",
      `${q(request)},${q(org)},${q(JSON.stringify(payload))}::jsonb`,
    );
  const draftAccess = (who, org, run) =>
    rpc(who, "company_course_draft_access", `${q(org)},${q(run)}`);
  const draftSnapshot = (who, org, run) =>
    rpc(who, "company_course_draft_snapshot", `${q(org)},${q(run)}`);
  const saveRun = async (who, id, fields, expectedRevision) => {
    const revision =
      expectedRevision ??
      (await draftSnapshot(who, fields.organisation_id, id)).revision;
    return rpc(
      who,
      "save_course_run",
      `${q(id)},${q(JSON.stringify({ ...fields, expected_revision: revision }))}::jsonb`,
    );
  };
  const session = {
    starts_at: "2064-05-04T10:00:00+02:00",
    ends_at: "2064-05-04T13:00:00+02:00",
  };
  const template = {
    format: "luminovia.course",
    version: 1,
    organisation_name: "Fictional description only",
    course: {
      title: "Fictional portable course",
      description: "Course teaching objectives",
      exam_required: true,
      topics: [topic],
      planning_budget: {
        amount: 900,
        currency: "EUR",
        rate_unit: "fixed_total",
      },
    },
    run: {
      time_zone: "Europe/Berlin",
      delivery_type: "onsite",
      venue: "Fictional seminar centre",
      sessions: [session],
      teaching_language: "de",
      exam_required: false,
    },
  };
  const request = randomUUID();
  await assert.rejects(() => save(customer, otherCompany, template), /42501/);
  await assert.rejects(() => save(learner, company, template), /42501/);
  await assert.rejects(
    () =>
      save(customer, company, {
        ...template,
        materials: [{ name: "File outside this import scope" }],
      }),
    /22023/,
  );
  const created = await save(customer, company, template, request);
  assert.deepEqual(await save(customer, company, template, request), created);
  assert.equal(created.client_request_id, null);
  assert.equal(created.job_id, null);
  assert.equal(created.published, false);
  assert.equal(
    await sql(
      `select creation_origin from public.course_runs where id=${q(created.course_run_id)}`,
    ),
    "company",
  );
  assert.equal(
    await sql(
      `select owner_organisation_id from public.course_templates where id=${q(created.template_id)}`,
    ),
    company,
  );
  const budget = await rpc(
    customer,
    "course_template_planning_budget",
    q(created.template_id),
  );
  assert.equal(budget.amount, 900);
  assert.equal(budget.platform_percent, undefined);
  assert.equal(
    await draftAccess(customer, company, created.course_run_id),
    true,
  );
  assert.equal(
    await draftAccess(foreign, company, created.course_run_id),
    false,
  );
  assert.equal(
    await draftAccess(customer, otherCompany, created.course_run_id),
    false,
  );

  // The download composes a portable file from the exact published API
  // relations. Verify their current RLS tenant boundary and native reimport.
  const exactRunPackage = (who, org) =>
    actor(
      who,
      `
    select jsonb_build_object('format','luminovia.course','version',1,
      'course',jsonb_build_object('title',template.title,'description',template.description,
        'syllabus',template.syllabus,'prerequisites',template.prerequisites,
        'exam_required',template.exam_required,'topics',(
          select jsonb_agg(jsonb_build_object('kind',topic.kind,'label_de',topic.label_de,'label_en',topic.label_en))
          from public.course_template_topics links join public.topics topic on topic.id=links.topic_id
          where links.template_id=template.id)),
      'run',jsonb_build_object('time_zone',run.time_zone,'delivery_type',run.delivery_type,
        'teaching_language',run.teaching_language,'sessions',(
          select jsonb_agg(jsonb_build_object('starts_at',slot.starts_at,'ends_at',slot.ends_at)
            order by slot.starts_at)
          from public.course_sessions slot where slot.course_run_id=run.id)))
    from public.course_runs run join public.course_templates template on template.id=run.template_id
    where run.id=${q(created.course_run_id)} and run.organisation_id=${q(org)}
  `,
    );
  assert.equal(await exactRunPackage(foreign, company), "");
  assert.equal(await exactRunPackage(customer, otherCompany), "");
  const portableCopy = JSON.parse(await exactRunPackage(customer, company));
  assert.equal(portableCopy.course.exam_required, true);
  assert.deepEqual(portableCopy.course.topics, [topic]);
  const copied = await save(customer, company, portableCopy);
  assert.notEqual(copied.course_run_id, created.course_run_id);
  assert.notEqual(copied.template_id, created.template_id);
  assert.equal(copied.published, false);
  assert.equal(copied.job_id, null);
  assert.equal(
    await actor(
      customer,
      `select exam_required from public.course_templates where id=${q(copied.template_id)}`,
    ),
    "t",
  );
  assert.equal(
    await actor(
      customer,
      `select count(*) from public.course_template_topics where template_id=${q(copied.template_id)} and topic_id=${q(topicId)}`,
    ),
    "1",
  );
  const copiedDraft = await draftSnapshot(
    customer,
    company,
    copied.course_run_id,
  );
  assert.deepEqual(
    copiedDraft.run.course_sessions.map(({ starts_at, ends_at }) => ({
      starts_at,
      ends_at,
    })),
    portableCopy.run.sessions,
  );

  const update = {
    template_id: created.template_id,
    organisation_id: company,
    time_zone: "Europe/Berlin",
    delivery_type: "onsite",
    venue: "Updated fictional seminar centre",
    sessions: [session],
    teaching_language: "de",
  };
  const initiallyRead = await draftSnapshot(
    customer,
    company,
    created.course_run_id,
  );
  assert.match(initiallyRead.revision, /^[0-9a-f]{64}$/);
  assert.equal(
    new Date(initiallyRead.run.course_sessions[0].starts_at).toISOString(),
    new Date(session.starts_at).toISOString(),
  );
  await assert.rejects(
    () => draftSnapshot(foreign, company, created.course_run_id),
    /42501/,
  );
  // An unrelated company is denied even when its edit lacks a revision and
  // it supplies its own organisation in place of the draft's real owner.
  await assert.rejects(
    () =>
      rpc(
        foreign,
        "save_course_run",
        `${q(created.course_run_id)},${q(JSON.stringify({ ...update, organisation_id: otherCompany }))}::jsonb`,
      ),
    /42501/,
  );
  await assert.rejects(
    () =>
      rpc(
        customer,
        "save_course_run",
        `${q(created.course_run_id)},${q(JSON.stringify(update))}::jsonb`,
      ),
    /22023/,
  );
  const rescheduled = {
    ...update,
    sessions: [{ ...session, starts_at: "2064-05-04T10:15:00+02:00" }],
  };
  assert.equal(
    await saveRun(
      customer,
      created.course_run_id,
      rescheduled,
      initiallyRead.revision,
    ),
    created.course_run_id,
  );
  assert.equal(
    await sql(
      `select venue from public.course_runs where id=${q(created.course_run_id)}`,
    ),
    update.venue,
  );
  await assert.rejects(
    () =>
      saveRun(customer, created.course_run_id, update, initiallyRead.revision),
    /PT409/,
  );
  const currentDraft = await draftSnapshot(
    customer,
    company,
    created.course_run_id,
  );
  assert.equal(
    new Date(currentDraft.run.course_sessions[0].starts_at).toISOString(),
    "2064-05-04T08:15:00.000Z",
  );
  await assert.rejects(
    () =>
      saveRun(foreign, created.course_run_id, update, currentDraft.revision),
    /42501/,
  );
  await assert.rejects(
    () =>
      saveRun(customer, created.course_run_id, { ...update, published: true }),
    /42501/,
  );
  await assert.rejects(
    () =>
      saveRun(customer, created.course_run_id, {
        ...update,
        exam_required: true,
      }),
    /42501/,
  );
  await saveRun(
    customer,
    created.course_run_id,
    { ...rescheduled, archived: true },
    currentDraft.revision,
  );
  await assert.rejects(
    () =>
      saveRun(
        customer,
        created.course_run_id,
        { ...rescheduled, archived: false },
        currentDraft.revision,
      ),
    /PT409/,
  );
  assert.equal(
    await sql(
      `select archived_at is not null from public.course_runs where id=${q(created.course_run_id)}`,
    ),
    "t",
  );
  await saveRun(customer, created.course_run_id, {
    ...update,
    archived: false,
  });
  await sql(
    `update public.course_runs set published=true where id=${q(created.course_run_id)}`,
  );
  assert.equal(
    await draftAccess(customer, company, created.course_run_id),
    false,
  );
  await assert.rejects(
    () => saveRun(customer, created.course_run_id, update),
    /42501/,
  );

  const offerPackage = {
    ...template,
    course: {
      title: "Customer's fictional assignment",
      description: "Exact objective for approval",
    },
    run: {
      time_zone: "Europe/Berlin",
      delivery_type: "onsite",
      venue: "Fictional seminar centre",
      sessions: [session],
    },
    offer: {
      linked_course: false,
      audience: "marketplace",
      publication: "published",
      terms: "Proposed company terms",
      requires_contract: true,
      claim_deadline: "2064-05-02T09:00:00+02:00",
      pricing: {
        basis: "gross",
        amount: 800,
        total_amount: 800,
        currency: "EUR",
        rate_unit: "fixed_total",
      },
    },
  };
  await assert.rejects(
    () =>
      save(customer, company, {
        ...offerPackage,
        offer: {
          ...offerPackage.offer,
          assignee: { display_name: "Any instructor" },
        },
      }),
    /22023/,
  );
  await assert.rejects(
    () =>
      save(customer, company, {
        ...offerPackage,
        offer: {
          ...offerPackage.offer,
          pricing: { ...offerPackage.offer.pricing, platform_percent: 5 },
        },
      }),
    /22023/,
  );
  await assert.rejects(
    () =>
      save(customer, company, {
        ...offerPackage,
        offer: { ...offerPackage.offer, linked_course: true },
      }),
    /22023/,
  );
  const orderRequest = randomUUID();
  const order = await save(customer, company, offerPackage, orderRequest);
  assert.equal(order.course_run_id, null);
  assert.equal(order.template_id, null);
  assert.equal(order.job_id, null);
  assert.ok(order.client_request_id);
  assert.equal(await sql(`select count(*) from public.jobs`), "0");
  assert.equal(
    await sql(
      `select status from private.client_course_requests where id=${q(order.client_request_id)}`,
    ),
    "submitted",
  );
  const brief = await rpc(
    customer,
    "client_request_brief",
    q(order.client_request_id),
  );
  assert.equal(brief.portable_offer.terms, offerPackage.offer.terms);
  assert.equal(brief.portable_offer.requires_contract, true);
  await assert.rejects(
    () => rpc(foreign, "client_request_brief", q(order.client_request_id)),
    /42501/,
  );
  await assert.rejects(
    () =>
      rpc(
        customer,
        "publish_client_request",
        `${q(order.client_request_id)},null,'Final staff terms',false,null`,
      ),
    /42501/,
  );
  await rpc(customer, "cancel_client_request", q(order.client_request_id));
  assert.equal(
    await sql(
      `select status from private.client_course_requests where id=${q(order.client_request_id)}`,
    ),
    "cancelled",
  );
  assert.deepEqual(
    await save(customer, company, offerPackage, orderRequest),
    order,
  );
  const readyForApproval = await save(customer, company, offerPackage);
  const postedJob = await rpc(
    admin,
    "publish_client_request",
    `${q(readyForApproval.client_request_id)},null,'Final staff terms',false,null`,
  );
  assert.equal(
    await sql(
      `select terms from public.jobs where id=${q(postedJob)} and status='published'`,
    ),
    "Final staff terms",
  );
  await assert.rejects(
    () =>
      rpc(
        customer,
        "cancel_client_request",
        q(readyForApproval.client_request_id),
      ),
    /42501|22023|55000/,
  );

  // A company import still shares the standard customer quota. Replays return the original receipt.
  await sql(`insert into private.client_course_requests(organisation_id, requested_by, client_id, payload)
    select organisation_id, requested_by, gen_random_uuid(), payload
    from private.client_course_requests cross join generate_series(1, 18)
    where id=${q(order.client_request_id)}`);
  await assert.rejects(() => save(customer, company, offerPackage), /54000/);
  assert.deepEqual(
    await save(customer, company, offerPackage, orderRequest),
    order,
  );

  // The permanent deletion path remains the reviewed native workflow. An
  // unrelated company cannot preview it, and publication excludes the run.
  await rpc(
    admin,
    "set_company_premium",
    `${q(company)},true,0,${q(randomUUID())}`,
  );
  const operational = await save(customer, company, template);
  const earlyPreview = await rpc(
    customer,
    "deletion_preview",
    `'course_run',${q(operational.course_run_id)}`,
  );
  assert.equal(earlyPreview.can_confirm, true);
  const staffContent = {
    modules: [
      {
        id: randomUUID(),
        title: "Private staff module",
        description: "Prepared course content",
        lessons: [
          {
            id: randomUUID(),
            title: "Private staff lesson",
            objectives: "Prepare the first exercise",
            duration_minutes: 15,
            body: {
              type: "doc",
              content: [
                {
                  type: "paragraph",
                  content: [
                    { type: "text", text: "Unreleased instructor material." },
                  ],
                },
              ],
            },
          },
        ],
      },
    ],
  };
  const draftInput = {
    published_version: 0,
    draft_version: 0,
    content: staffContent,
  };
  await rpc(
    admin,
    "course_content_action",
    `${q(operational.course_run_id)},'save_draft',${q(JSON.stringify(draftInput))}::jsonb`,
  );
  await assert.rejects(
    () =>
      rpc(
        customer,
        "deletion_confirm",
        `${q(earlyPreview.plan_id)},${q(randomUUID())},'DELETE'`,
      ),
    /42501/,
  );
  await assert.rejects(
    () =>
      rpc(
        customer,
        "deletion_preview",
        `'course_run',${q(operational.course_run_id)}`,
      ),
    /42501/,
  );
  await saveRun(customer, operational.course_run_id, {
    ...update,
    template_id: operational.template_id,
    archived: true,
  });
  assert.equal(
    await sql(
      `select archived_at is not null from public.course_runs where id=${q(operational.course_run_id)}`,
    ),
    "t",
  );
  assert.deepEqual(
    JSON.parse(
      await sql(`select content from private.course_content_drafts
    where course_run_id=${q(operational.course_run_id)}`),
    ),
    staffContent,
  );

  await assert.rejects(
    () =>
      rpc(
        customer,
        "deletion_preview",
        `'course_run',${q(created.course_run_id)}`,
      ),
    /42501/,
  );
  const deletable = await save(customer, company, template);
  await assert.rejects(
    () =>
      rpc(
        foreign,
        "deletion_preview",
        `'course_run',${q(deletable.course_run_id)}`,
      ),
    /42501/,
  );
  await assert.rejects(
    () =>
      rpc(
        customer,
        "deletion_preview",
        `'course_template',${q(deletable.template_id)}`,
      ),
    /42501/,
  );
  const performDeletion = async (kind, id) => {
    const preview = await rpc(
      customer,
      "deletion_preview",
      `${q(kind)},${q(id)}`,
    );
    assert.equal(preview.can_confirm, true);
    const operation = await rpc(
      customer,
      "deletion_confirm",
      `${q(preview.plan_id)},${q(randomUUID())},'DELETE'`,
    );
    const permit = await rpc(
      customer,
      "deletion_execution",
      q(operation.operation_id),
    );
    const worker = (statement) =>
      sql(`begin;set local role service_role;
      set local request.jwt.claims='{"role":"service_role"}';${statement};commit;`);
    const args = `${q(operation.operation_id)},${q(permit.permit_id)}`;
    const scoped = JSON.parse(
      await worker(`select public._deletion_work(${args})`),
    );
    assert.deepEqual(scoped.objects, []);
    await worker(`select public._deletion_apply(${args})`);
    const finished = JSON.parse(
      await worker(`select public._deletion_complete(${args},true,true)`),
    );
    assert.equal(finished.status, "completed");
  };
  await performDeletion("course_run", deletable.course_run_id);
  assert.equal(
    await sql(
      `select count(*) from public.course_runs where id=${q(deletable.course_run_id)}`,
    ),
    "0",
  );
  await performDeletion("course_template", deletable.template_id);
  assert.equal(
    await sql(
      `select count(*) from public.course_templates where id=${q(deletable.template_id)}`,
    ),
    "0",
  );

  // Spreadsheet imports use the same scoped native creation authority. The
  // receipt confirms one creation without permitting edits or publication.
  const importSpreadsheet = (who, kind, fields, rowKey = randomUUID()) =>
    rpc(
      who,
      "import_table_row",
      `${q(rowKey)},${q(kind)},null,${q(JSON.stringify(fields))}::jsonb`,
    );
  const spreadsheetTitle = "Fictional spreadsheet template";
  const templateRow = {
    title: spreadsheetTitle,
    owner_organisation_id: company,
  };
  const templateKey = randomUUID();
  assert.deepEqual(
    await Promise.all([
      importSpreadsheet(customer, "course-template", templateRow, templateKey),
      importSpreadsheet(customer, "course-template", templateRow, templateKey),
    ]),
    [true, true],
  );
  await assert.rejects(
    () =>
      importSpreadsheet(
        customer,
        "course-template",
        { ...templateRow, title: "Changed title" },
        templateKey,
      ),
    /PT409/,
  );
  await assert.rejects(
    () => importSpreadsheet(foreign, "course-template", templateRow),
    /42501/,
  );
  const courseTemplateId = await sql(
    `select id from public.course_templates where title=${q(spreadsheetTitle)} and owner_organisation_id=${q(company)}`,
  );
  assert.match(courseTemplateId, /^[0-9a-f-]{36}$/);
  await importSpreadsheet(foreign, "course-template", {
    ...templateRow,
    owner_organisation_id: otherCompany,
  });
  const foreignTemplateId = await sql(
    `select id from public.course_templates where title=${q(spreadsheetTitle)} and owner_organisation_id=${q(otherCompany)}`,
  );
  const draftRow = {
    template_id: courseTemplateId,
    organisation_id: company,
    time_zone: "Europe/Berlin",
    delivery_type: "onsite",
    venue: "Fictional spreadsheet venue",
    published: false,
    archived: false,
    sessions: [session],
  };
  await assert.rejects(
    () =>
      importSpreadsheet(customer, "course-draft", {
        ...draftRow,
        template_id: foreignTemplateId,
      }),
    /42501/,
  );
  await assert.rejects(
    () => importSpreadsheet(foreign, "course-draft", draftRow),
    /42501/,
  );
  await assert.rejects(
    () =>
      importSpreadsheet(customer, "course-draft", {
        ...draftRow,
        published: true,
      }),
    /42501/,
  );
  const draftKey = randomUUID();
  assert.equal(
    await importSpreadsheet(customer, "course-draft", draftRow, draftKey),
    true,
  );
  assert.equal(
    await importSpreadsheet(customer, "course-draft", draftRow, draftKey),
    true,
  );
  assert.equal(
    await sql(`select count(*) from public.course_runs run
    where run.template_id=${q(courseTemplateId)} and run.organisation_id=${q(company)}
      and not run.published and run.creation_origin='company' and run.archived_at is null
      and not exists (select 1 from public.jobs job where job.course_run_id=run.id)`),
    "1",
  );

  const removableRequest = randomUUID();
  const revocable = await save(customer, company, template, removableRequest);
  const revocablePreview = await rpc(
    customer,
    "deletion_preview",
    `'course_run',${q(revocable.course_run_id)}`,
  );
  assert.equal(revocablePreview.can_confirm, true);
  await sql(`update public.client_organisation_memberships set removed_at=now()
    where user_id=${q(customer)} and organisation_id=${q(company)}`);
  await assert.rejects(
    () =>
      rpc(
        customer,
        "deletion_confirm",
        `${q(revocablePreview.plan_id)},${q(randomUUID())},'DELETE'`,
      ),
    /42501/,
  );
  await assert.rejects(
    () => save(customer, company, template, removableRequest),
    /42501/,
  );
  await assert.rejects(
    () => importSpreadsheet(customer, "course-draft", draftRow),
    /42501/,
  );
  assert.equal(
    await sql(
      `select count(*) from public.course_runs where id=${q(revocable.course_run_id)}`,
    ),
    "1",
  );
});
