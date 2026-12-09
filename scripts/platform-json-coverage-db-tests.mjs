/** Check the extended public plan and safe record picker on an isolated PostgreSQL installation. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { readFile } from "node:fs/promises";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("platform_json_coverage", async ({ actor, sql }) => {
  const [
    admin,
    manager,
    lecturer,
    template,
    run,
    courseClass,
    contact,
    venue,
    hiddenVenue,
    ownTemplate,
    otherTemplate,
  ] = Array.from({ length: 11 }, randomUUID);
  const companies = [1, 2, 3].map(
    (number) => `d3ab9a8f-0b41-4a64-a43d-00000000000${number}`,
  );
  await sql(`
    insert into auth.users(id) values (${q(admin)}),(${q(manager)}),(${q(lecturer)});
    insert into public.user_roles(user_id,role) values
      (${q(admin)},'admin'),(${q(manager)},'management'),(${q(lecturer)},'lecturer');
    insert into public.organisations(id,name,archived_at) values
      (${q(companies[0])},'Fictional 100% Acme',null),(${q(companies[1])},'Fictional 100% Studio',null),
      (${q(companies[2])},'Fictional 100X Archive',now());
    insert into public.course_templates(id,title) values (${q(template)},'Fictional picker course');
    insert into public.course_runs(id,template_id,organisation_id)
      values (${q(run)},${q(template)},${q(companies[0])});
    insert into public.course_sessions(course_run_id,starts_at,ends_at)
      values (${q(run)},'2043-06-07T10:00:00Z','2043-06-07T12:00:00Z');
    insert into private.course_classes(id,organisation_id,name,meeting_url)
      values (${q(courseClass)},${q(companies[0])},'Fictional picker class','https://example.invalid/private-meeting');
    insert into public.organisation_contacts(id,organisation_id,name,email,phone,notes)
      values (${q(contact)},${q(companies[0])},'Fictional picker contact','secret@example.invalid','555-0123','private note');
    insert into private.training_venues(id,organisation_id,details) values
      (${q(venue)},${q(companies[0])},'{"name":"Fictional picker room","notes":"private access notes"}'),
      (${q(hiddenVenue)},${q(companies[2])},'{"name":"Fictional picker hidden room"}');
    insert into private.work_task_templates(id,creator_id,title,shared,items) values
      (${q(ownTemplate)},${q(admin)},'Fictional picker own workflow',false,'[]'),
      (${q(otherTemplate)},${q(manager)},'Fictional picker other workflow',true,'[]');
  `);

  const rpc = (who, name, args) =>
    actor(
      who,
      `set local request.path=${q(`/rpc/${name}`)};
      set local request.method='POST'; select public.require_portal_access();
      select public.${name}(${args})`,
      "aal2",
    ).then(JSON.parse);
  const literal = (value) => (value === null ? "null" : q(value));
  const targets = (
    kind,
    query = null,
    after = null,
    limit = null,
    who = admin,
  ) =>
    rpc(
      who,
      "platform_json_targets",
      `${q(kind)},${literal(query)},${literal(after)},${limit}`,
    );
  const plan = (
    operations,
    { apply = true, request = randomUUID(), who = admin } = {},
  ) =>
    rpc(
      who,
      "platform_json_plan",
      `${q(JSON.stringify({ format: "luminovia.platform.plan", version: 1, operations }))},${q(request)},${apply}`,
    );

  // UUID pagination never repeats the last item. A literal percent is part of
  // the search string, and labels never expose the rest of the source record.
  const first = await targets("company", "  100% ", null, 1, manager);
  assert.deepEqual(first, {
    items: [{ id: companies[0], label: "Fictional 100% Acme" }],
    next_cursor: companies[0],
  });
  const second = await targets(
    "company",
    "100%",
    first.next_cursor,
    1,
    manager,
  );
  assert.deepEqual(second, {
    items: [{ id: companies[1], label: "Fictional 100% Studio" }],
    next_cursor: null,
  });
  const defaultPage = JSON.parse(
    await actor(
      manager,
      `
    set local request.path='/rpc/platform_json_targets';
    set local request.method='GET'; select public.require_portal_access();
    select public.platform_json_targets(p_kind => 'company')
  `,
    ),
  );
  assert.ok(defaultPage.items.some(({ id }) => id === companies[0]));
  assert.ok(defaultPage.items.length <= 20);
  assert.deepEqual(
    (await targets("company", companies[2].toUpperCase())).items,
    [{ id: companies[2], label: "Fictional 100X Archive" }],
  );
  await assert.rejects(
    () => targets("company", null, null, null, lecturer),
    /42501/,
  );
  await assert.rejects(() => targets("organisation_private_details"), /22023/);
  await assert.rejects(() => targets("company", "x".repeat(121)), /22023/);
  await assert.rejects(() => targets("company", null, null, 51), /22023/);
  assert.deepEqual((await targets("course_run", "PICKER COURSE")).items, [
    { id: run, label: "Fictional picker course · 2043-06-07" },
  ]);
  assert.deepEqual((await targets("company_class", "picker class")).items, [
    { id: courseClass, label: "Fictional picker class" },
  ]);
  assert.deepEqual((await targets("company_contact", "picker contact")).items, [
    { id: contact, label: "Fictional picker contact" },
  ]);
  assert.deepEqual((await targets("training_venue", "picker")).items, [
    { id: venue, label: "Fictional picker room" },
  ]);
  assert.deepEqual((await targets("work_template", "picker")).items, [
    { id: ownTemplate, label: "Fictional picker own workflow" },
  ]);
  assert.deepEqual(
    (await targets("work_template", "picker", null, null, manager)).items,
    [{ id: otherTemplate, label: "Fictional picker other workflow" }],
  );
  console.log(
    "PASS Target lookup applies literal search, UUID pagination and native visibility to projected names",
  );

  // Exercise the shipped example against the public plan, then export its
  // native marketplace snapshot and verify exact retry keeps one assignment.
  const publicationExample = JSON.parse(
    await readFile(
      new URL(
        "./examples/platform-json/publish-assignment.example.json",
        import.meta.url,
      ),
      "utf8",
    ),
  );
  const [publishCommand] = publicationExample.operations;
  publishCommand.values.organisation_id = companies[0];
  const publicationRequest = randomUUID();
  await plan([publishCommand], { apply: false, request: publicationRequest });
  assert.equal(
    await sql(
      `select count(*) from public.jobs where title=${q(publishCommand.values.package.offer.title)}`,
    ),
    "0",
  );
  const publication = await plan([publishCommand], {
    request: publicationRequest,
  });
  const publishedJob = publication.results[0].id;
  assert.equal(
    await sql(`select status from public.jobs where id=${q(publishedJob)}`),
    "published",
  );
  const exportedAssignment = await rpc(
    admin,
    "course_json_export",
    `null,null,${q(publishedJob)},true,false,false`,
  );
  assert.equal(exportedAssignment.offer.publication, "published");
  assert.equal(
    exportedAssignment.offer.pricing.amount,
    publishCommand.values.package.offer.pricing.amount,
  );
  assert.deepEqual(
    exportedAssignment.run.sessions.map(({ starts_at, ends_at }) => [
      Date.parse(starts_at),
      Date.parse(ends_at),
    ]),
    publishCommand.values.package.run.sessions.map(({ starts_at, ends_at }) => [
      Date.parse(starts_at),
      Date.parse(ends_at),
    ]),
  );
  assert.deepEqual(
    await plan([publishCommand], { request: publicationRequest }),
    publication,
  );
  console.log(
    "PASS The shipped assignment example publishes and exports its price and dates exactly once",
  );

  const preference = {
    key: "interface",
    kind: "ui_preferences",
    action: "read",
  };
  const before = (await plan([preference])).results[0];
  const nextTheme = before.values.theme === "dark" ? "light" : "dark";
  const readiness = {
    key: "readiness",
    kind: "course_readiness",
    action: "read",
    id: run,
  };
  const currentReadiness = (await plan([readiness])).results[0];
  const nextRequired = !currentReadiness.values.materials_required;
  const mixed = [
    {
      key: "owner-company",
      kind: "company",
      action: "create",
      values: { name: "Fictional mixed company" },
    },
    {
      key: "owner-venue",
      kind: "training_venue",
      action: "create",
      values: {
        organisation_id: { $ref: "owner-company" },
        details: {
          name: "Fictional linked venue",
          city: "Fictional City",
          country: "AU",
          time_zone: "Australia/Brisbane",
        },
      },
    },
    {
      ...preference,
      action: "update",
      revision: before.revision,
      values: { theme: nextTheme },
    },
    {
      ...readiness,
      action: "update",
      revision: currentReadiness.revision,
      values: { materials_required: nextRequired },
    },
  ];
  const request = randomUUID();
  const rehearsal = await plan(mixed, { apply: false, request });
  assert.equal(
    rehearsal.results[1].values.organisation_id,
    rehearsal.results[0].id,
  );
  assert.equal(rehearsal.results[2].values.theme, nextTheme);
  assert.equal(rehearsal.results[3].values.materials_required, nextRequired);
  assert.equal(
    (await targets("company", "Fictional mixed company")).items.length,
    0,
  );
  assert.equal(
    (await targets("training_venue", "Fictional linked venue")).items.length,
    0,
  );
  assert.deepEqual((await plan([preference])).results[0], before);
  assert.deepEqual((await plan([readiness])).results[0], currentReadiness);

  const applied = await plan(mixed, { request });
  assert.deepEqual(await plan(mixed, { request }), applied);
  assert.deepEqual(
    (await targets("training_venue", "Fictional linked venue")).items,
    [{ id: applied.results[1].id, label: "Fictional linked venue" }],
  );
  assert.equal((await plan([preference])).results[0].values.theme, nextTheme);
  assert.equal(
    (await plan([readiness])).results[0].values.materials_required,
    nextRequired,
  );
  await assert.rejects(() => plan([{ ...preference, id: run }]), /22023/);
  console.log(
    "PASS A mixed course, company, operations and preference plan rolls back and commits together",
  );

  const newRecords = await plan([
    {
      key: "topic",
      kind: "taxonomy_topic",
      action: "create",
      values: {
        label_de: "Fiktives Löschthema",
        label_en: "Fictional removable topic",
        kind: "topic",
      },
    },
    {
      key: "announcement",
      kind: "announcement_draft",
      action: "create",
      values: {
        title_de: "Fiktive Löschvorschau",
        title_en: "Fictional removable draft",
        body_de: "Fiktiver Hinweis",
        body_en: "Fictional message",
        starts_at: "2064-05-01T10:00:00Z",
        ends_at: "2064-05-02T10:00:00Z",
      },
    },
  ]);
  for (const [result, kind] of newRecords.results.map((result, index) => [
    result,
    ["topic", "announcement"][index],
  ])) {
    const operation = {
      key: "remove",
      kind: result.kind,
      action: "delete",
      id: result.id,
    };
    await assert.rejects(
      () => plan([operation], { apply: false, who: manager }),
      /42501/,
    );
    const preview = (await plan([operation], { apply: false })).results[0];
    assert.equal(preview.values.kind, kind);
    assert.equal(preview.values.can_confirm, true);
    assert.match(preview.revision, /^[0-9a-f]{64}$/);
    assert.equal(
      await sql(
        `select count(*) from private.deletion_plans where target_id=${q(result.id)}`,
      ),
      "0",
    );
    assert.equal(
      await sql(
        `select count(*) from private.deletion_operations where target_id=${q(result.id)}`,
      ),
      "0",
    );
    const confirmed = {
      ...operation,
      revision: preview.revision,
      values: { confirmation: "DELETE" },
    };
    const request = randomUUID();
    const queued = (await plan([confirmed], { request })).results[0];
    assert.equal(queued.values.kind, kind);
    assert.equal(queued.values.status, "pending");
    assert.deepEqual((await plan([confirmed], { request })).results[0], queued);
    assert.equal(
      await sql(
        `select count(*) from private.deletion_operations where target_id=${q(result.id)}`,
      ),
      "1",
    );
  }
  console.log(
    "PASS Topic and announcement deletion aliases use native preview, authorization and exact queued receipts",
  );
});
