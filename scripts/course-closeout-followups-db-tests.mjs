/** Exercise the real closeout queue with owned fictional PostgreSQL records. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("course_closeout_followups", async ({ sql, actor }) => {
  const [admin, manager, peer, learner, company, run, template, session] =
    Array.from({ length: 8 }, randomUUID);
  const roles = [
    [admin, "admin"],
    [manager, "management"],
    [peer, "management"],
    [learner, "participant"],
  ];
  await sql(`
    insert into auth.users(id,email,email_confirmed_at) values
      ${roles.map(([id]) => `(${q(id)},${q(id + "@closeout-fixture.invalid")},now())`).join(",")};
    insert into public.user_roles(user_id,role) values
      ${roles.map(([id, role]) => `(${q(id)},${q(role)})`).join(",")};
    insert into public.organisations(id,name) values (${q(company)},'Fictional provider');
    insert into public.course_templates(id,title) values (${q(template)},'Fictional course');
    insert into public.course_runs(id,template_id,organisation_id,published) values (${q(run)},${q(template)},${q(company)},true);
  `);
  const rpc = async (who, expression) =>
    JSON.parse(await actor(who, `select public.${expression}`));
  const list = (
    who = admin,
    beforeAt = "null",
    beforeId = "null",
    limit = 30,
  ) => rpc(who, `course_closeout_followups(${beforeAt},${beforeId},${limit})`);
  const setPremium = (enabled, version) =>
    rpc(
      admin,
      `set_company_premium(${q(company)},${enabled},${version},${q(randomUUID())})`,
    );
  await setPremium(true, 0);
  await sql(`
    insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
    values (${q(session)},${q(run)},now()-interval '5 days',now()-interval '4 days');
    insert into public.course_enrolments(course_run_id,user_id,enrolled_by) values (${q(run)},${q(learner)},${q(admin)});
    insert into private.course_submission_settings values (${q(run)},true);
    insert into private.course_timed_exams(run_id,title,visible_from,starts_at,ends_at,pass_percent)
    values (${q(run)},'Fictional exam',now()-interval '6 days',now()-interval '4 days',now()-interval '3 days',60);
  `);
  const task = await rpc(
    admin,
    `save_work_task(null,${q(JSON.stringify({ title: "Unrelated operation", description: "Private test metadata", scope: "operations", state: "open", due_at: null, time_zone: "Europe/Berlin", assignee_id: manager, source_message_id: null }))}::jsonb,0,${q(randomUUID())})`,
  );
  assert.deepEqual(await list(), { items: [], next_cursor: null });
  const reviewed = await rpc(admin, `course_closeout(${q(run)})`);
  const closed = await rpc(
    admin,
    `confirm_course_closeout(${q(run)},${q(reviewed.review_token)},${q(JSON.stringify({ attendance: manager, grade: peer, submission: manager }))}::jsonb)`,
  );
  const attendance = closed.followups.attendance.task_id;
  const grade = closed.followups.grade.task_id;
  const submission = closed.followups.submission.task_id;
  const expected = [attendance, grade, submission].sort().reverse();
  const visible = await list();
  assert.deepEqual(
    visible.items.map(({ id }) => id),
    expected,
  );
  assert.ok(
    visible.items.every(
      (item) =>
        item.course_title === "Fictional course" && item.state === "open",
    ),
  );
  assert.ok(!visible.items.some(({ id }) => id === task.id));
  assert.deepEqual(Object.keys(visible.items[0]).sort(), [
    "course_title",
    "due_at",
    "id",
    "state",
    "time_zone",
    "title",
  ]);
  assert.equal(visible.next_cursor, null);
  assert.equal(
    await sql(
      `select count(distinct created_at) from private.work_tasks where id in (${expected.map(q).join(",")})`,
    ),
    "1",
  );
  const ids = [];
  let page = await list(admin, "null", "null", 1);
  while (true) {
    assert.equal(page.items.length, 1);
    ids.push(page.items[0].id);
    if (!page.next_cursor) break;
    assert.equal(page.next_cursor.id, page.items[0].id);
    assert.ok(ids.length < 3, "Cursor must advance even though timestamps tie");
    page = await list(admin, q(page.next_cursor.at), q(page.next_cursor.id), 1);
  }
  assert.deepEqual(ids, expected);
  await assert.rejects(list(learner), /42501/);
  await assert.rejects(list(admin, "null", q(attendance)), /22023/);
  await assert.rejects(list(admin, q("infinity"), q(attendance)), /22023/);
  await assert.rejects(list(admin, "null", "null", 101), /22023/);
  assert.equal(
    await sql(
      "select has_function_privilege('anon','public.course_closeout_followups(timestamptz,uuid,integer)','execute')",
    ),
    "f",
  );
  console.log(
    "PASS Confirmed course follow-ups exclude unrelated operations and page timestamp ties without leaking extra fields",
  );

  // Distinguish course management permission from the blanket operational task view.
  await sql(
    "delete from public.role_permissions where role='management' and permission='jobs.manage'",
  );
  assert.deepEqual(
    new Set((await list(manager)).items.map(({ id }) => id)),
    new Set([attendance, submission]),
  );
  assert.deepEqual(
    (await list(peer)).items.map(({ id }) => id),
    [grade],
  );
  await assert.rejects(
    rpc(manager, `course_closeout_followup(${q(grade)})`),
    /42501/,
  );
  const details = await rpc(
    manager,
    `course_closeout_followup(${q(attendance)})`,
  );
  const progress = await rpc(
    manager,
    `set_course_closeout_followup_state(${q(attendance)},'doing',${details.version})`,
  );
  assert.equal(
    (await list(manager)).items.find(({ id }) => id === attendance).state,
    "doing",
  );
  await rpc(
    manager,
    `set_course_closeout_followup_state(${q(attendance)},'done',${progress.version})`,
  );
  assert.deepEqual(
    (await list(manager)).items.map(({ id }) => id),
    [submission],
  );
  await sql(`update public.profiles set active=false where id=${q(peer)}`);
  await assert.rejects(list(peer), /42501/);
  await sql(
    "delete from public.role_permissions where role='management' and permission='courses.manage'",
  );
  await assert.rejects(list(manager), /42501/);
  console.log(
    "PASS Current task authority and active course management are required, and completed tasks leave the queue",
  );

  await setPremium(false, 1);
  assert.deepEqual(await list(), { items: [], next_cursor: null });
  await assert.rejects(
    rpc(admin, `course_closeout_followup(${q(submission)})`),
    /42501/,
  );
  await setPremium(true, 2);
  assert.equal((await list()).items.length, 2);
  await sql(
    `update public.course_runs set archived_at=clock_timestamp() where id=${q(run)}`,
  );
  assert.deepEqual(await list(), { items: [], next_cursor: null });
  await assert.rejects(
    rpc(admin, `course_closeout_followup(${q(submission)})`),
    /42501/,
  );
  console.log(
    "PASS Company LMS downgrade and course archiving remove access from the queue and detail",
  );
});
