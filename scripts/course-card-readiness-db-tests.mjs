/** Check the bounded course card projection against installed PostgreSQL roles and scores. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("course_card_readiness", async ({ sql, actor }) => {
  const [
    admin,
    manager,
    lecturer,
    peer,
    companyUser,
    learner,
    company,
    template,
    assigned,
    historic,
    archived,
    missing,
    job,
  ] = Array.from({ length: 13 }, randomUUID);
  const roles = [
    [admin, "admin"],
    [manager, "management"],
    [lecturer, "lecturer"],
    [peer, "lecturer"],
    [companyUser, "client"],
    [learner, "participant"],
  ];
  await sql(`insert into auth.users(id,email,email_confirmed_at)
    values ${roles.map(([id]) => `(${q(id)},${q(`${id}@example.invalid`)},now())`).join(",")};
    insert into public.user_roles(user_id,role)
    values ${roles.map(([id, role]) => `(${q(id)},${q(role)})`).join(",")};
    insert into public.organisations(id,name) values (${q(company)},'Fictional course company');
    insert into public.client_organisation_memberships(user_id,organisation_id)
      values (${q(companyUser)},${q(company)});
    insert into public.course_templates(id,title,description)
      values (${q(template)},'Fictional training','Description is not part of a card');
    insert into public.course_runs(id,template_id,organisation_id)
      values (${q(assigned)},${q(template)},${q(company)}),
        (${q(historic)},${q(template)},${q(company)}),(${q(archived)},${q(template)},${q(company)});
    update public.course_runs set archived_at=now() where id=${q(archived)};
    insert into public.course_sessions(course_run_id,starts_at,ends_at)
      values (${q(assigned)},now()+interval '10 days',now()+interval '10 days 1 hour'),
        (${q(historic)},now()-interval '61 days',now()-interval '60 days');
    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)
      values (${q(job)},${q(assigned)},'Fictional booked role','Fictional course company','online',
        'filled',100,'EUR','fixed_total',100,'Fictional terms');
    insert into public.job_claims(job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version)
      values (${q(job)},${q(lecturer)},${q(randomUUID())},100,'EUR','fixed_total',100,'Fictional terms',1);
    insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
      values (${q(assigned)},${q(learner)},'enrolled',${q(admin)})`);

  const ids = (values) =>
    `array[${values.map((id) => (id === null ? "null" : q(id))).join(",")}]::uuid[]`;
  const read = async (who, expression) =>
    JSON.parse(await actor(who, `select ${expression}`));
  const cards = (who, values) =>
    read(who, `public.course_card_readiness(${ids(values)})`);
  const detail = async (who, runId) => {
    const [{ id, title, percentage, completed_count, applicable_count }] =
      await read(who, `public.course_readiness(${q(runId)})`);
    return { id, title, percentage, completed_count, applicable_count };
  };

  const request = [historic, missing, assigned, historic, archived];
  const expected = [
    await detail(admin, historic),
    await detail(admin, assigned),
  ];
  assert.deepEqual(await cards(admin, request), expected);
  assert.deepEqual(await cards(manager, request), expected);
  assert.deepEqual(await cards(admin, []), []);
  assert.deepEqual(await cards(admin, Array(24).fill(assigned)), [expected[1]]);
  for (const expression of [
    "null",
    ids([assigned, null]),
    ids(Array(25).fill(assigned)),
    `array[array[${q(assigned)},${q(historic)}]]::uuid[]`,
  ]) {
    await assert.rejects(
      () => read(admin, `public.course_card_readiness(${expression})`),
      /22023/,
    );
  }
  console.log(
    "PASS Ordered cards include only the five current score fields and enforce the batch bound",
  );

  assert.deepEqual(await cards(lecturer, request), [
    await detail(lecturer, assigned),
  ]);
  for (const who of [peer, companyUser])
    assert.deepEqual(await cards(who, request), []);
  await assert.rejects(() => cards(learner, request), /42501/);
  for (const role of ["anon", "service_role"]) {
    await assert.rejects(
      () =>
        sql(`begin;set local role ${role};
      select public.course_card_readiness(${ids([assigned])}); rollback;`),
      /42501/,
    );
  }
  assert.equal(
    await sql(
      `select prosecdef from pg_proc where oid='public.course_card_readiness(uuid[])'::regprocedure`,
    ),
    "f",
  );
  await sql(`update public.profiles set active=false where id=${q(lecturer)}`);
  await assert.rejects(() => cards(lecturer, request), /42501/);
  console.log(
    "PASS Current teaching and staff authority isolate cards from unrelated, inactive and anonymous callers",
  );

  await read(admin, "public.set_platform_lms_enabled(false,0)");
  const payload = await actor(
    admin,
    `set local request.path='/rpc/course_card_readiness';
    set local request.method='POST'; do $$begin perform public.require_portal_access();end;$$;
    select public.course_card_readiness(${ids([assigned])})`,
  );
  assert.deepEqual(JSON.parse(payload), [await detail(admin, assigned)]);
  console.log(
    "PASS The native pre-request path and score remain available when the platform LMS is off",
  );
});
