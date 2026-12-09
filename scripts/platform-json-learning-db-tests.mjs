/** Validate platform JSON through the native class, contact and programme writers. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("platform_json_learning", async ({ sql, actor }) => {
  const [admin, organisation, template, firstCourse, secondCourse] = Array.from(
    { length: 5 },
    randomUUID,
  );
  await sql(`
    insert into auth.users (id,email,email_confirmed_at) values (${q(admin)},'json-learning@example.invalid',now());
    insert into public.user_roles (user_id,role) values (${q(admin)},'admin');
    insert into public.organisations (id,name) values (${q(organisation)},'Fictional JSON school');
    insert into public.course_templates (id,title) values (${q(template)},'Fictional JSON lesson');
    insert into public.course_runs (id,template_id,organisation_id,published,time_zone) values
      (${q(firstCourse)},${q(template)},${q(organisation)},true,'UTC'),
      (${q(secondCourse)},${q(template)},${q(organisation)},true,'UTC');
  `);

  const execute = async (
    operations,
    { requestId = randomUUID(), apply = true } = {},
  ) => {
    const document = {
      format: "luminovia.platform.plan",
      version: 1,
      operations,
    };
    const result = JSON.parse(
      await actor(
        admin,
        `select public.platform_json_plan(${q(JSON.stringify(document))}::jsonb,${q(requestId)},${apply});`,
        "aal2",
      ),
    );
    assert.equal(result.format, "luminovia.platform.result");
    assert.equal(result.applied, apply);
    return result.results;
  };
  const target = ({ key, kind, id }) => ({ key, kind, id });
  const edit = (resource, action, changes) => ({
    ...target(resource),
    action,
    revision: resource.revision,
    ...(changes && { values: changes }),
  });
  const read = async (...resources) =>
    execute(
      resources.map((resource) => ({ ...target(resource), action: "read" })),
    );
  const curriculum = {
    overview: "Fictional outcomes",
    elective_count: 1,
    steps: [
      { objectives: "Practice one", remediation: "Review one", required: true },
      {
        objectives: "Practice two",
        remediation: "Review two",
        required: false,
      },
    ],
  };
  const prerequisites = [{ position: 2, mode: "all", requires: [1] }];
  const creates = [
    {
      key: "group",
      kind: "company_class",
      action: "create",
      values: {
        organisation_id: organisation,
        name: "Fictional class",
      },
    },
    {
      key: "contact",
      kind: "company_contact",
      action: "create",
      values: {
        organisation_id: organisation,
        name: "Fictional contact",
        email: "office@example.invalid",
      },
    },
    {
      key: "programme",
      kind: "learning_program",
      action: "create",
      values: {
        organisation_id: organisation,
        title: "Fictional programme",
        sequential: true,
        course_ids: [firstCourse, secondCourse],
        curriculum,
        path_rules: prerequisites,
      },
    },
  ];
  const requestId = randomUUID();
  const rehearsal = await execute(creates, { requestId, apply: false });
  assert.deepEqual(
    rehearsal.map((resource) => resource.values.organisation_id),
    creates.map(() => organisation),
  );
  assert.equal(
    await sql(
      `select count(*) from private.course_classes where organisation_id=${q(organisation)}`,
    ),
    "0",
  );
  assert.equal(
    await sql(
      `select count(*) from public.organisation_contacts where organisation_id=${q(organisation)}`,
    ),
    "0",
  );
  assert.equal(
    await sql(
      `select count(*) from private.learning_programs where organisation_id=${q(organisation)}`,
    ),
    "0",
  );

  const created = await execute(creates, { requestId });
  assert.deepEqual(await execute(creates, { requestId }), created);

  // Existing sensitive notes and meeting links belong to native screens.
  const [group, contact, programme] = created;
  await sql(`
    update private.course_classes set meeting_url='https://classroom.example.invalid/room' where id=${q(group.id)};
    update public.organisation_contacts set notes='Fictional private note' where id=${q(contact.id)};
  `);
  const [storedGroup, storedContact, storedProgramme] = await read(
    group,
    contact,
    programme,
  );
  assert.deepEqual(storedGroup.values, {
    organisation_id: organisation,
    name: "Fictional class",
  });
  assert.deepEqual(storedContact.values, {
    organisation_id: organisation,
    name: "Fictional contact",
    position: "",
    phone: "",
    email: "office@example.invalid",
    archived: false,
  });
  assert.deepEqual(storedProgramme.values.course_ids, [
    firstCourse,
    secondCourse,
  ]);
  assert.deepEqual(storedProgramme.values.curriculum, curriculum);
  assert.deepEqual(storedProgramme.values.path_rules, prerequisites);

  const [renamed, repositioned, revised] = await execute([
    edit(storedGroup, "update", { name: "Renamed fictional class" }),
    edit(storedContact, "update", { position: "Course coordinator" }),
    edit(storedProgramme, "update", {
      curriculum: { ...curriculum, overview: "Revised outcomes" },
    }),
  ]);
  assert.notEqual(renamed.revision, storedGroup.revision);
  assert.notEqual(repositioned.revision, storedContact.revision);
  assert.notEqual(revised.revision, storedProgramme.revision);
  assert.equal(
    await sql(
      `select meeting_url from private.course_classes where id=${q(group.id)}`,
    ),
    "https://classroom.example.invalid/room",
  );
  assert.equal(
    await sql(
      `select notes from public.organisation_contacts where id=${q(contact.id)}`,
    ),
    "Fictional private note",
  );
  assert.equal(
    await sql(
      `select private.learning_program_curriculum(${q(programme.id)})->'steps'->${q(secondCourse)}->>'required'`,
    ),
    "false",
  );
  assert.deepEqual((await read(revised))[0].values.path_rules, prerequisites);
  await assert.rejects(
    execute([
      edit(renamed, "update", { name: "Must roll back" }),
      edit(storedContact, "update", { position: "Outdated edit" }),
    ]),
    /PT409/,
  );
  assert.equal((await read(renamed))[0].values.name, "Renamed fictional class");

  const [cleared] = await execute([
    edit(revised, "update", { path_rules: [] }),
  ]);
  assert.deepEqual((await read(cleared))[0].values.path_rules, []);
  await execute([edit(repositioned, "archive"), edit(cleared, "archive")]);
  const [archivedContact, archivedProgramme] = await read(
    repositioned,
    cleared,
  );
  assert.equal(archivedContact.values.archived, true);
  assert.equal(archivedProgramme.values.archived, true);
  assert.equal(
    archivedProgramme.values.curriculum.overview,
    "Revised outcomes",
  );
});

console.log(
  "Platform JSON class, contact and learning programme database tests passed.",
);
