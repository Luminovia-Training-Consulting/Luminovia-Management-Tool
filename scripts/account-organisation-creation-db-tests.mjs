/** Exercise account organisation creation and its actor-scoped retry contract. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

assert.equal(
  process.env.PORTAL_TEST_MODE,
  "1",
  "An owned portal test run is required.",
);
assert.match(
  process.env.PORTAL_DB_CONTAINER ?? "",
  /^supabase_db_luminovia-portal-test-(?:[a-f0-9]{8}|[a-f0-9]{32})$/,
);

await withTestDatabase("account_org", async ({ actor, sql }) => {
  const manager = randomUUID();
  const colleague = randomUUID();
  const learner = randomUUID();
  const request = randomUUID();
  const existing = randomUUID();
  const name = "Fictional Account Organisation";
  const create = (who, requestId = request, organisationName = name) =>
    actor(
      who,
      `select public.create_account_organisation(${q(requestId)},${q(organisationName)})`,
    );
  const unexpected = /ERROR:\s+22023:/;
  const denied = /ERROR:\s+42501:/;

  await sql(`
    insert into auth.users(id,email,email_confirmed_at) values
      ${[manager, colleague, learner].map((id) => `(${q(id)},${q(`${id}@example.invalid`)},now())`).join(",")};
    insert into public.user_roles(user_id,role) values
      (${q(manager)},'management'),(${q(colleague)},'management'),(${q(learner)},'participant');
    insert into public.role_permissions(role,permission) values
      ('management','organisations.manage') on conflict do nothing;
    insert into public.organisations(id,name) values (${q(existing)},${q(name)});
  `);

  await assert.rejects(
    sql(
      `begin; set local role anon; select public.create_account_organisation(${q(request)},${q(name)}); rollback;`,
    ),
    denied,
  );
  await assert.rejects(create(learner), denied);
  await assert.rejects(create(manager, request, " \t\n"), unexpected);
  await assert.rejects(create(manager, request, "a".repeat(201)), unexpected);
  await assert.rejects(
    actor(
      manager,
      `select public.create_account_organisation(null,${q(name)})`,
    ),
    unexpected,
  );
  const [created, retried] = await Promise.all([
    create(manager),
    create(manager, request, ` ${name} `),
  ]);
  assert.match(created, /^[a-f0-9-]{36}$/);
  assert.equal(retried, created);
  assert.notEqual(created, existing);
  assert.equal(
    await sql(`select count(*) from public.organisations organisation
      where organisation.id=${q(created)} and organisation.name=${q(name)}
      and organisation.archived_at is null and not exists (
        select 1 from private.company_premium_settings premium
        where premium.organisation_id=organisation.id and premium.enabled
      )`),
    "1",
  );
  assert.equal(
    await sql(`select count(*) from public.audit_events
      where resource_id=${q(created)} and actor_id=${q(manager)} and action='organisation.saved'`),
    "1",
  );
  await assert.rejects(
    create(manager, request, "Different organisation"),
    unexpected,
  );

  const other = await create(colleague);
  assert.notEqual(other, created);
  assert.notEqual(other, existing);
  assert.equal(await create(colleague), other);
  await sql(
    `delete from public.user_roles where user_id=${q(manager)} and role='management'`,
  );
  await assert.rejects(create(manager), denied);
  await assert.rejects(create(manager, randomUUID()), denied);

  await sql(`delete from public.organisations where id=${q(other)}`);
  await assert.rejects(create(colleague), unexpected);
  assert.equal(
    await sql(
      `select count(*) from public.organisations where name=${q(name)}`,
    ),
    "2",
  );
});

console.log("Account organisation creation database checks passed.");
