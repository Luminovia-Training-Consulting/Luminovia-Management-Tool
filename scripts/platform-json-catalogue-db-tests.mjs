/** Test the private platform driver on real scoped native records and actions. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("platform_json_catalogue", async ({ sql }) => {
  const [admin, manager, lecturer, participant] = Array.from(
    { length: 4 },
    () => randomUUID(),
  );
  await sql(`
    insert into auth.users(id) values (${q(admin)}),(${q(manager)}),(${q(lecturer)}),(${q(participant)});
    insert into public.user_roles(user_id,role) values
      (${q(admin)},'admin'),(${q(manager)},'management'),(${q(lecturer)},'lecturer'),(${q(participant)},'participant');
  `);
  const literal = (value) => (value === null ? "null" : q(value));
  const call = (
    action,
    kind,
    id = null,
    revision = null,
    values = {},
    request = randomUUID(),
  ) =>
    `select private.platform_json_catalogue(${q(action)},${q(kind)},${literal(id)},${literal(revision)},${q(JSON.stringify(values))}::jsonb,${q(request)})`;
  // The driver is deliberately ungranted. The fixture emulates the dispatcher's
  // SQL execution role while retaining the actual signed actor ID for native gates.
  const delegate = (who, ...args) =>
    sql(`begin;
    set local request.jwt.claims=${q(JSON.stringify({ sub: who, role: "authenticated" }))};
    ${call(...args)};
    commit;`).then(JSON.parse);
  const staff = (...args) => delegate(manager, ...args);
  const elevated = (...args) => delegate(admin, ...args);

  await assert.rejects(
    () =>
      delegate(participant, "create", "company", null, null, {
        name: "Private campus",
      }),
    /42501/,
  );
  await assert.rejects(
    () =>
      staff("create", "lecturer", null, null, {
        display_name: "Fictional account",
      }),
    /22023/,
  );
  await assert.rejects(
    () =>
      staff("create", "company", null, null, {
        name: "Extra fields",
        private_role: "admin",
      }),
    /22023/,
  );
  const company = await staff("create", "company", null, null, {
    name: "Fictional platform company",
    city: "Fictional city",
    assignment_customer_visibility: { mode: "scheduled", lead_hours: 48 },
  });
  assert.deepEqual(Object.keys(company).sort(), [
    "editable",
    "id",
    "revision",
    "values",
  ]);
  assert.ok(company.editable.includes("name"));
  assert.equal(company.values.assignment_customer_visibility.lead_hours, 48);
  assert.equal(company.values.archived, false);
  assert.deepEqual(await staff("read", "company", company.id), company);
  const alternate = await staff(
    "update",
    "company",
    company.id,
    company.revision,
    { city: "Another fictional city" },
  );
  assert.equal(alternate.values.name, company.values.name);
  await assert.rejects(
    () =>
      staff("update", "company", company.id, company.revision, {
        city: "Stale edit",
      }),
    /PT409/,
  );

  const standard = await staff("read", "company_lms", company.id);
  assert.ok(standard.editable.includes("entitled"));
  await assert.rejects(
    delegate(participant, "update", "company_lms", company.id, standard.revision, {entitled: true}),
    /42501/,
  );
  const premium = await staff(
    "update",
    "company_lms",
    company.id,
    standard.revision,
    { entitled: true, delegated: true },
  );
  assert.deepEqual(premium.values, {
    entitled: true,
    active: true,
    delegated: true,
  });
  await assert.rejects(
    () => staff("archive", "company_lms", company.id, premium.revision),
    /22023/,
  );
  const initialLecturer = await staff("read", "lecturer", lecturer);
  const renamed = await staff(
    "update",
    "lecturer",
    lecturer,
    initialLecturer.revision,
    { display_name: "Fictional lecturer" },
  );
  assert.equal(renamed.values.display_name, "Fictional lecturer");
  await assert.rejects(
    () => staff("archive", "lecturer", lecturer, renamed.revision),
    /22023/,
  );

  const template = await staff("create", "course_template", null, null, {
    title: "Fictional reviewed template",
    owner_organisation_id: company.id,
    exam_required: true,
  });
  const sessions = [
    {
      starts_at: "2042-06-07T09:00:00+10:00",
      ends_at: "2042-06-07T12:00:00+10:00",
    },
  ];
  const course = await staff("create", "course_run", null, null, {
    template_id: template.id,
    organisation_id: company.id,
    time_zone: "Australia/Brisbane",
    sessions,
    exam_required: false,
  });
  assert.equal(course.values.exam_required, false);
  assert.equal(course.values.published, false);
  assert.equal(
    new Date(course.values.sessions[0].starts_at).toISOString(),
    "2042-06-06T23:00:00.000Z",
  );
  const archivedCourse = await staff(
    "archive",
    "course_run",
    course.id,
    course.revision,
  );
  assert.equal(archivedCourse.values.archived, true);
  const currentTemplate = await staff("read", "course_template", template.id);
  const archivedTemplate = await staff(
    "archive",
    "course_template",
    template.id,
    currentTemplate.revision,
  );
  assert.equal(archivedTemplate.values.archived, true);
  await assert.rejects(
    () =>
      staff("create", "course_run", null, null, {
        template_id: template.id,
        sessions,
      }),
    /22023/,
  );

  const offerPackage = {
    format: "luminovia.course",
    version: 1,
    course: { title: "Fictional platform order" },
    run: { time_zone: "Australia/Brisbane", delivery_type: "online", sessions },
    offer: {
      linked_course: false,
      audience: "marketplace",
      terms: "Fictional assignment terms",
      pricing: {
        basis: "net",
        amount: 350,
        total_amount: 350,
        currency: "EUR",
        rate_unit: "fixed_total",
      },
    },
  };
  const offer = await elevated("create", "job", null, null, {
    organisation_id: company.id,
    package: offerPackage,
  });
  assert.match(offer.revision, /^[1-9][0-9]*$/);
  assert.equal(offer.values.status, "draft");
  const edited = await elevated("update", "job", offer.id, offer.revision, {
    description: "Updated platform order description",
    reason: "Fictional scheduling team review",
  });
  assert.equal(edited.values.description, "Updated platform order description");
  await assert.rejects(
    () => elevated("archive", "job", offer.id, offer.revision),
    /PT409/,
  );
  const archivedOffer = await elevated(
    "archive",
    "job",
    offer.id,
    edited.revision,
    { reason: "Fictional training order retired" },
  );
  assert.equal(archivedOffer.values.status, "archived");

  const linkedTemplate = await elevated(
    "create",
    "course_template",
    null,
    null,
    {
      title: "Fictional template for existing-run offer",
      owner_organisation_id: company.id,
    },
  );
  const linkedRun = await elevated("create", "course_run", null, null, {
    template_id: linkedTemplate.id,
    organisation_id: company.id,
    time_zone: "Australia/Brisbane",
    sessions,
  });
  const linkedOffer = {
    organisation_id: company.id,
    run_id: linkedRun.id,
    run_revision: linkedRun.revision,
    offer: {
      linked_course: true,
      audience: "marketplace",
      terms: "Fictional terms for an existing course",
      pricing: {
        basis: "gross",
        amount: 600,
        total_amount: 600,
        currency: "EUR",
        rate_unit: "fixed_total",
        platform_percent: 50,
      },
    },
  };
  await elevated(
    "update",
    "course_template",
    linkedTemplate.id,
    linkedTemplate.revision,
    { title: "Revised source course title" },
  );
  await assert.rejects(
    () => elevated("create", "job", null, null, linkedOffer),
    /PT409/,
  );
  const reviewedRun = await elevated("read", "course_run", linkedRun.id);
  const reviewedOffer = { ...linkedOffer, run_revision: reviewedRun.revision };
  await assert.rejects(
    () =>
      elevated("create", "job", null, null, {
        ...reviewedOffer,
        package: offerPackage,
      }),
    /22023/,
  );
  await assert.rejects(
    () =>
      elevated("create", "job", null, null, {
        ...reviewedOffer,
        organisation_id: randomUUID(),
      }),
    /42501/,
  );
  const createdLinkedOffer = await elevated(
    "create",
    "job",
    null,
    null,
    reviewedOffer,
  );
  assert.equal(createdLinkedOffer.values.title, "Revised source course title");
  assert.equal(
    await sql(
      `select course_run_id from public.jobs where id=${q(createdLinkedOffer.id)}`,
    ),
    linkedRun.id,
  );
  assert.equal(
    await sql(
      `select count(*) from public.course_runs where template_id=${q(linkedTemplate.id)}`,
    ),
    "1",
  );
  assert.deepEqual(
    createdLinkedOffer.values.sessions,
    reviewedRun.values.sessions,
  );

  assert.equal(
    await sql(
      "select has_function_privilege('authenticated','private.platform_json_catalogue(text,text,uuid,text,jsonb,uuid)','execute')",
    ),
    "f",
  );
});
