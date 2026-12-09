/** Exercise the real plan gateway and native catalogue writes in an isolated database. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("platform_json_plan", async ({ actor, sql }) => {
  const [admin, manager, lecturer, existing] = Array.from(
    { length: 4 },
    randomUUID,
  );
  await sql(`
    insert into auth.users(id) values (${q(admin)}),(${q(manager)}),(${q(lecturer)});
    insert into public.user_roles(user_id,role) values
      (${q(admin)},'admin'),(${q(manager)},'management'),(${q(lecturer)},'lecturer');
    insert into public.organisations(id,name,city) values
      (${q(existing)},'Fictional JSON original','Fictional original city');
  `);

  const document = (operations) => ({
    format: "luminovia.platform.plan",
    version: 1,
    operations,
  });
  const plan = async (
    input,
    { apply = true, request = randomUUID(), who = admin } = {},
  ) =>
    JSON.parse(
      await actor(
        who,
        `set local request.path='/rpc/platform_json_plan';
         set local request.method='POST';
         select public.require_portal_access();
         select public.platform_json_plan(
      ${q(JSON.stringify(input))}::jsonb,${q(request)},${apply}
    )`,
        "aal2",
      ),
    );
  const readCompany = (id, key = "current-company") => ({
    key,
    kind: "company",
    action: "read",
    id,
  });
  const createCompany = (name, key = "new-company") => ({
    key,
    kind: "company",
    action: "create",
    values: { name },
  });
  const companyCount = (name) =>
    sql(`select count(*) from public.organisations where name=${q(name)}`);

  const read = document([readCompany(existing)]);
  await assert.rejects(() => plan(read, { who: lecturer }), /42501/);
  const pureReadRequest = randomUUID();
  const pureRead = await plan(read, { who: manager, request: pureReadRequest });
  assert.equal(pureRead.applied, true);
  assert.equal(pureRead.results[0].values.name, "Fictional JSON original");
  assert.equal(
    await sql(`select count(*) from private.platform_json_plan_receipts
    where request_id=${q(pureReadRequest)}`),
    "0",
  );

  await assert.rejects(() => plan({ ...read, unsupported: true }), /22023/);
  await assert.rejects(
    () => plan(document([{ ...read.operations[0], kind: "profiles" }])),
    /22023/,
  );
  await assert.rejects(
    () => plan(document([read.operations[0], read.operations[0]])),
    /22023/,
  );
  await assert.rejects(
    () => plan(document([{ ...read.operations[0], id: "unknown" }])),
    /22023/,
  );
  await assert.rejects(
    () =>
      plan(
        document(
          Array.from({ length: 26 }, (_, index) =>
            readCompany(existing, `read-${index}`),
          ),
        ),
      ),
    /22023/,
  );
  const tooLarge = {
    ...read.operations[0],
    values: { context: "z".repeat(525_000) },
  };
  await assert.rejects(() => plan(document([tooLarge])), /22023/);
  await assert.rejects(
    () =>
      plan(
        document([
          read.operations[0],
          {
            key: "delete-one",
            kind: "company",
            action: "delete",
            id: existing,
          },
        ]),
        { apply: false },
      ),
    /22023/,
  );

  const rolledBackName = "Fictional JSON failed atomic plan";
  const invalidRef = document([
    createCompany(rolledBackName),
    {
      key: "failed-template",
      kind: "course_template",
      action: "create",
      values: {
        title: "Fictional failed template",
        owner_organisation_id: { $ref: "unknown-create" },
      },
    },
  ]);
  const failedRequest = randomUUID();
  await assert.rejects(
    () => plan(invalidRef, { request: failedRequest }),
    /22023[\s\S]*platform-operation:failed-template/,
  );
  assert.equal(await companyCount(rolledBackName), "0");
  assert.equal(
    await sql(
      `select count(*) from private.platform_json_plan_receipts where request_id=${q(failedRequest)}`,
    ),
    "0",
  );
  console.log(
    "PASS Plan structure, current staff authority and a failed later native operation are checked atomically",
  );

  const organisationName = "Fictional JSON planned company";
  const templateTitle = "Fictional JSON planned template";
  const sharedRequest = randomUUID();
  const linked = document([
    createCompany(organisationName),
    {
      key: "new-template",
      kind: "course_template",
      action: "create",
      values: {
        title: templateTitle,
        owner_organisation_id: { $ref: "new-company" },
      },
    },
    {
      key: "new-course",
      kind: "course_run",
      action: "create",
      values: {
        template_id: { $ref: "new-template" },
        organisation_id: { $ref: "new-company" },
        time_zone: "Australia/Brisbane",
        sessions: [
          {
            starts_at: "2042-06-07T09:00:00+10:00",
            ends_at: "2042-06-07T12:00:00+10:00",
          },
        ],
      },
    },
    {
      key: "new-assignment",
      kind: "job",
      action: "create",
      values: {
        organisation_id: { $ref: "new-company" },
        run_id: { $ref: "new-course" },
        offer: {
          linked_course: true,
          audience: "marketplace",
          terms: "Fictional linked assignment terms",
          pricing: {
            basis: "gross",
            amount: 600,
            total_amount: 600,
            currency: "EUR",
            rate_unit: "fixed_total",
            platform_percent: 50,
          },
        },
      },
    },
  ]);
  const auditCount = await sql("select count(*) from public.audit_events");
  const preview = await plan(linked, { apply: false, request: sharedRequest });
  assert.equal(preview.format, "luminovia.platform.result");
  assert.equal(preview.version, 1);
  assert.equal(preview.applied, false);
  assert.equal(
    preview.results[1].values.owner_organisation_id,
    preview.results[0].id,
  );
  assert.equal(preview.results[3].values.status, "draft");
  assert.equal(await companyCount(organisationName), "0");
  assert.equal(
    await sql(
      `select count(*) from public.course_templates where title=${q(templateTitle)}`,
    ),
    "0",
  );
  assert.equal(
    await sql("select count(*) from public.audit_events"),
    auditCount,
  );
  assert.equal(
    await sql(
      `select count(*) from private.platform_json_plan_receipts where request_id=${q(sharedRequest)}`,
    ),
    "0",
  );

  const [committed, simultaneousRetry] = await Promise.all([
    plan(linked, { request: sharedRequest }),
    plan(linked, { request: sharedRequest }),
  ]);
  assert.deepEqual(simultaneousRetry, committed);
  assert.equal(committed.applied, true);
  assert.equal(committed.results[0].values, undefined);
  assert.equal(committed.results[1].values, undefined);
  assert.equal(await companyCount(organisationName), "1");
  assert.equal(
    await sql(
      `select owner_organisation_id from public.course_templates where id=${q(committed.results[1].id)}`,
    ),
    committed.results[0].id,
  );
  assert.equal(
    await sql(
      `select count(*) from public.course_templates where title=${q(templateTitle)}`,
    ),
    "1",
  );
  assert.equal(
    await sql(
      `select course_run_id from public.jobs where id=${q(committed.results[3].id)}`,
    ),
    committed.results[2].id,
  );
  assert.equal(
    await sql(
      `select count(*) from public.jobs where course_run_id=${q(committed.results[2].id)}`,
    ),
    "1",
  );
  assert.equal(
    await sql(
      `select octet_length(request_digest) from private.platform_json_plan_receipts where request_id=${q(sharedRequest)}`,
    ),
    "32",
  );
  await assert.rejects(
    () =>
      plan(document([createCompany("Another fictional company")]), {
        request: sharedRequest,
      }),
    /22023/,
  );
  assert.equal(await companyCount("Another fictional company"), "0");
  console.log(
    "PASS Rehearsal rolls back derived IDs and audit writes; parallel exact requests commit one linked batch",
  );

  const mixedName = "Fictional JSON mixed result";
  const mixed = document([readCompany(existing), createCompany(mixedName)]);
  const mixedRequest = randomUUID();
  const first = await plan(mixed, { who: manager, request: mixedRequest });
  assert.equal(first.results[0].values.city, "Fictional original city");
  await plan(
    document([
      {
        key: "update-company",
        kind: "company",
        action: "update",
        id: existing,
        revision: first.results[0].revision,
        values: { city: "Fictional changed city" },
      },
    ]),
  );
  const again = await plan(mixed, { who: manager, request: mixedRequest });
  assert.equal(again.results[0].values.city, "Fictional changed city");
  assert.deepEqual(again.results[1], first.results[1]);
  assert.equal(await companyCount(mixedName), "1");
  assert.equal(
    await sql(`select operation_receipts->0 from private.platform_json_plan_receipts
    where request_id=${q(mixedRequest)}`),
    "null",
  );
  assert.equal(
    await sql(`select private.deletion_selector(private.deletion_scope('account',${q(manager)}),
    'private.platform_json_plan_receipts')`),
    `(x.actor_id='${manager}'::uuid)`,
  );
  await sql(
    `delete from public.user_roles where user_id=${q(manager)} and role='management'`,
  );
  await assert.rejects(
    () => plan(mixed, { who: manager, request: mixedRequest }),
    /42501/,
  );
  console.log(
    "PASS Exact replay returns current authorized reads without persisting private values",
  );
});
