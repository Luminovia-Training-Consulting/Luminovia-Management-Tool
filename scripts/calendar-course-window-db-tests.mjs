/** Checks global course calendar SQL, cursor boundaries, and live RLS in PostgreSQL. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import {
  courseCalendarFixture,
  courseCalendarWindow,
} from "./testing/calendar-course-window-fixture.mjs";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("calendar_course_window", async ({ sql, actor }) => {
  const admin = randomUUID(),
    client = randomUUID(),
    lecturer = randomUUID();
  const fixture = courseCalendarFixture(client);
  await sql(`insert into auth.users(id,email) values
        (${q(admin)},'calendar-window-admin@example.invalid'),
        (${q(client)},'calendar-window-company@example.invalid'),
        (${q(lecturer)},'calendar-window-lecturer@example.invalid');
      insert into public.user_roles(user_id,role) values
        (${q(admin)},'admin'),(${q(client)},'client'),(${q(lecturer)},'lecturer');
      ${fixture.seed}`);

  const from = q(courseCalendarWindow.p_from),
    to = q(courseCalendarWindow.p_to);
  const page = (who, after = null) =>
    actor(
      who,
      `select public.calendar_course_runs(
        ${from},${to},${after === null ? "null" : q(after)})`,
    ).then(JSON.parse);

  // Use the previous direct query's scalar overlap predicates as an independent oracle.
  const oldIds = (who) =>
    actor(
      who,
      `select coalesce(jsonb_agg(run.id order by run.id),'[]'::jsonb)
      from public.course_runs run where run.published and run.archived_at is null and exists (
        select from public.course_sessions session where session.course_run_id=run.id
        and session.starts_at<${to} and session.ends_at>${from})`,
    ).then(JSON.parse);
  const first = await page(admin);
  const second = await page(admin, first.next_after);
  assert.equal(first.items.length, 250);
  assert.equal(first.next_after, first.items.at(-1).id);
  assert.equal(second.items.length, 1);
  assert.equal(second.next_after, null);
  assert.equal(
    (await page(admin, first.items[0].id)).next_after,
    null,
    "Exactly 250 remaining rows end the scan",
  );
  const adminRows = [...first.items, ...second.items];
  assert.deepEqual(
    adminRows.map(({ id }) => id),
    fixture.adminIds,
  );
  assert.deepEqual(
    adminRows.map(({ id }) => id),
    await oldIds(admin),
  );
  assert.equal(
    adminRows.find(({ id }) => id === fixture.unownedRun).organisations,
    null,
  );

  const company = await page(client);
  assert.equal(company.next_after, null);
  assert.deepEqual(
    company.items.map(({ id }) => id),
    fixture.companyIds,
  );
  assert.deepEqual(
    company.items.map(({ id }) => id),
    await oldIds(client),
  );
  const own = company.items.find(({ id }) => id === fixture.ownRun);
  assert.equal(own.course_sessions.length, 2);
  assert.equal(own.course_sessions[0].id, fixture.overlapping);
  assert.equal(
    own.course_templates.course_template_topics[0].topics.id,
    fixture.topic,
  );
  assert.equal(own.organisations.name, "Fictional calendar company");
  const internal =
    (await sql("select edition from private.installation_identity")) ===
    "internal";
  if (internal)
    assert.equal(
      company.items.find(({ id }) => id === fixture.ownSharedRun)
        .course_templates,
      null,
    );
  const exclusiveTemplate = randomUUID();
  await sql(`insert into public.course_templates(id, title)
    values (${q(exclusiveTemplate)}, 'Fictional template used by one company');
    insert into public.course_runs(template_id, organisation_id)
    select ${q(exclusiveTemplate)}, organisation_id from public.course_runs where id=${q(fixture.ownRun)}`);
  const ownedTemplate = () =>
    actor(
      client,
      `select id from public.course_templates where id=${q(exclusiveTemplate)}`,
    );
  assert.equal(await ownedTemplate(), exclusiveTemplate);
  await sql(`insert into public.course_runs(template_id, organisation_id)
    values (${q(exclusiveTemplate)}, null)`);
  if (internal)
    assert.equal(
      await ownedTemplate(),
      "",
      "A run without a company prevents exclusive shared-template access",
    );
  console.log(
    "PASS Course calendar preserves half-open overlap, nullable metadata and the previous scoped rows across cursor pages",
  );

  assert.equal(
    await actor(
      lecturer,
      `select count(*) from public.course_sessions
        where course_run_id=${q(fixture.otherRun)}`,
    ),
    internal ? "0" : "1",
  );
  const lecturerRows = (await page(lecturer)).items;
  assert.deepEqual(
    lecturerRows.map(({ id }) => id),
    await oldIds(lecturer),
  );
  assert.deepEqual(
    lecturerRows,
    [],
    "Session access alone cannot disclose a course customer",
  );
  await sql(`insert into public.client_organisation_memberships(user_id, organisation_id)
    select ${q(client)}, organisation_id from public.course_runs where id=${q(fixture.otherRun)}`);
  assert.deepEqual(
    (await page(client)).items.map(({ id }) => id),
    internal ? [] : [...fixture.companyIds, fixture.otherRun].sort(),
    "An internal company-only calendar keeps the single-tenant catalogue rule",
  );
  await sql(`delete from public.client_organisation_memberships
    where user_id=${q(client)} and organisation_id=(select organisation_id from public.course_runs where id=${q(fixture.otherRun)})`);
  await sql(fixture.revoke);
  assert.deepEqual(await page(client), { items: [], next_after: null });
  await sql(`insert into public.user_roles(user_id, role) values (${q(client)}, 'admin')`);
  assert.deepEqual(
    await page(client),
    first,
    "A company role does not narrow the actor's independent administrative access",
  );

  await assert.rejects(
    actor(admin, `select public.calendar_course_runs(${to},${from})`),
    /22023/,
  );
  await assert.rejects(
    actor(admin, `select public.calendar_course_runs(${from},'infinity')`),
    /22023/,
  );
  await assert.rejects(
    actor(
      admin,
      `select public.calendar_course_runs(${from},'2092-01-01T00:00:00Z')`,
    ),
    /22023/,
  );
  await assert.rejects(
    sql(
      `begin;set local role anon;select public.calendar_course_runs(${from},${to});commit;`,
    ),
    /42501/,
  );
  console.log(
    "PASS Course calendar checks current membership and range bounds under the authenticated caller",
  );
});
