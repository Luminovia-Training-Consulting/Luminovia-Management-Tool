import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { createInterface } from "node:readline";
import { setTimeout as wait } from "node:timers/promises";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";
import { takeoverLecturerFixtures } from "./testing/takeover-fixtures.mjs";
// The holder only locks fictional fixture rows and always rolls back. Confirm
// the PostgreSQL dependency before probing any other row.
async function whileWriterWaits(
  { sql, actor, container, database },
  lock,
  caller,
  write,
  probe,
) {
  const holderTag = randomUUID();
  const writerTag = randomUUID();
  const holder = spawn("docker", [
    "exec",
    "-i",
    container,
    "psql",
    "-U",
    "postgres",
    "-d",
    database,
    "-X",
    "-qAt",
    "-v",
    "ON_ERROR_STOP=1",
  ]);
  const closed = once(holder, "close");
  void closed.catch(() => {});
  const output = createInterface({ input: holder.stdout })[
    Symbol.asyncIterator
  ]();
  let writer;
  let settled = false;
  try {
    holder.stdin.write(`begin;set local application_name=${q(holderTag)};
      set local statement_timeout='10s';set local idle_in_transaction_session_timeout='15s';
      ${lock};\n`);
    assert.equal((await output.next()).value, "held");
    writer = actor(
      caller,
      `set local application_name=${q(writerTag)};
      set local statement_timeout='12s';${write}`,
    ).then(
      (value) => {
        settled = true;
        return { value };
      },
      (error) => {
        settled = true;
        return { error };
      },
    );
    let observed = false;
    const deadline = Date.now() + 7000;
    while (!observed && !settled && Date.now() < deadline) {
      observed =
        (await sql(`select exists(
        select 1 from pg_stat_activity waiter join pg_stat_activity holder
          on holder.pid=any(pg_blocking_pids(waiter.pid))
        where waiter.datname=current_database() and waiter.application_name=${q(writerTag)}
          and holder.application_name=${q(holderTag)}
      )`)) === "t";
      if (!observed) await wait(25);
    }
    assert.ok(observed, "Writer must wait on the exact held PostgreSQL row");
    if (probe) assert.equal(await sql(probe), "available");
  } finally {
    if (!holder.stdin.destroyed) holder.stdin.end("rollback;\n\\q\n");
    const [exit] = await closed;
    await writer;
    assert.equal(exit, 0, "Fixture lock transaction must close cleanly");
  }
  const outcome = await writer;
  if (outcome.error) throw outcome.error;
  return outcome.value;
}

await withTestDatabase("course_delivery_assessment", async (fixture) => {
  const { sql, actor } = fixture;
  const [planner, teacher, adminOnly] = Array.from({ length: 3 }, randomUUID);
  await sql(`insert into auth.users(id,email,email_confirmed_at) values
      (${q(planner)},'fictional-planner@example.invalid',now()),(${q(teacher)},'fictional-teacher@example.invalid',now()),
      (${q(adminOnly)},'fictional-admin@example.invalid',now());
      insert into public.user_roles(user_id,role) values(${q(planner)},'admin'),(${q(teacher)},'lecturer'),(${q(adminOnly)},'admin');`);
  await takeoverLecturerFixtures(sql, [teacher]);
  const interval = (day) => ({
    starts_at: `2040-01-${day}T08:00:00Z`,
    ends_at: `2040-01-${day}T09:00:00Z`,
  });
  const make = async (label, day, status) => {
    const payload = {
      title: label,
      customer_name: "Fictional practice organisation",
      delivery_type: "onsite",
      location: "Fictional room A",
      time_zone: "Europe/Berlin",
      status,
      amount: 100,
      total_amount: 100,
      currency: "EUR",
      rate_unit: "fixed_total",
      terms: "Fictional accepted terms",
      requires_contract: false,
      topic_ids: [],
      sessions: [interval(day)],
    };
    const job = await actor(
      planner,
      `select public.create_job(${q(JSON.stringify(payload))}::jsonb)`,
    );
    const [run, org] = (
      await sql(
        `select run.id,run.organisation_id from public.jobs job join public.course_runs run on run.id=job.course_run_id where job.id=${q(job)}`,
      )
    ).split("|");
    return { job, run, org };
  };
  const claim = async (who, job) => {
    const offered = await actor(
      who,
      `select item->>'terms_version' from jsonb_array_elements(public.job_offers()) item where item->>'id'=${q(job)}`,
    );
    assert.match(offered, /^\d+$/);
    const outcome = JSON.parse(
      await actor(
        who,
        `select public.claim_job(${q(job)},${q(randomUUID())},${offered})`,
      ),
    );
    assert.equal(outcome.status, "confirmed");
  };
  const view = (run, who = planner, settings = "") =>
    actor(who, `${settings}select public.course_readiness(${q(run)})`)
      .then(JSON.parse)
      .then((rows) => rows[0]);
  const confirm = (run, settings = "") =>
    actor(
      planner,
      `${settings}select public.confirm_course_sessions(${q(run)},0,${q(randomUUID())})`,
    );
  const saveTask = (run, task, values, version, request) =>
    actor(
      planner,
      `select public.save_readiness_task(${q(run)},${task ? q(task) : "null"},
      ${q(JSON.stringify(values))}::jsonb,${version},${q(request)})`,
    );

  const open = await make(
    "Fictional administrator marketplace course",
    "05",
    "published",
  );
  await claim(adminOnly, open.job);
  await confirm(
    open.run,
    "set local timezone='UTC';set local datestyle='ISO, YMD';",
  );
  const adminOnlyChecked = await view(open.run, adminOnly);
  assert.equal(adminOnlyChecked.staffed, true);
  assert.equal(adminOnlyChecked.settings.sessions_confirmed, true);
  assert.equal(await sql(`select private.lecturer_user(${q(adminOnly)})`), "f");
  const adminDay = adminOnlyChecked.prepared_days.find(
    ({ lecturer_id }) => lecturer_id === adminOnly,
  );
  assert.ok(adminDay);
  await actor(
    adminOnly,
    `select public.mark_course_day_prepared(${q(open.run)},${q(adminDay.day)},${q(adminDay.schedule_key)})`,
  );
  assert.equal(
    (await view(open.run, adminOnly)).prepared_days[0].prepared,
    true,
  );
  const zone =
    "set local timezone='Europe/Berlin';set local datestyle='German, DMY';";
  assert.equal(
    (await view(open.run, planner, zone)).settings.sessions_confirmed,
    true,
  );
  console.log(
    "PASS Marketplace administrator preparation and confirmed schedule survive different database display settings",
  );

  const invited = await make("Fictional priority course", "08", "draft");
  const plan = {
    audience: "priority",
    opens_at: null,
    selection_ends_at: "2040-01-03T00:00:00Z",
    lecturer_ids: [teacher],
  };
  const planStatus = JSON.parse(
    await actor(
      planner,
      `select public.job_publication_action(${q(invited.job)},'schedule',1,${q(randomUUID())},${q(JSON.stringify(plan))}::jsonb)`,
    ),
  );
  assert.equal(planStatus.state, "active");
  await claim(teacher, invited.job);
  await confirm(invited.run, zone);
  await actor(
    planner,
    `select public.set_company_premium(${q(invited.org)},true,0,${q(randomUUID())})`,
  );
  const before = await view(invited.run);
  assert.equal(before.staffed, true);
  assert.equal(before.settings.sessions_confirmed, true);
  const day = before.prepared_days.find(
    ({ lecturer_id }) => lecturer_id === teacher,
  );
  assert.ok(day);
  await actor(
    teacher,
    `select public.mark_course_day_prepared(${q(invited.run)},${q(day.day)},${q(day.schedule_key)})`,
  );
  const values = {
    title: "Fictional readiness task",
    responsible_user_id: teacher,
    required: true,
    due_at: null,
    archived: false,
  };
  const taskRequest = randomUUID();
  const task = await saveTask(invited.run, null, values, 0, taskRequest);

  const examWindow = {
    title: "Fictional assessment",
    opens_at: "2040-01-08T08:10:00Z",
    closes_at: "2040-01-08T08:40:00Z",
    pass_percent: 60,
    questions: [{ prompt: "Fictional question", max_points: 10 }],
  };
  const exam = await whileWriterWaits(
    fixture,
    `select 'held' from public.jobs where id=${q(invited.job)} for update`,
    teacher,
    `select public.course_text_exam_action(${q(invited.run)},'save_exam',null,0,${q(JSON.stringify(examWindow))}::jsonb)`,
    `select 'available' from public.course_runs where id=${q(invited.run)} for no key update nowait`,
  );
  assert.equal(exam, "1");
  console.log(
    "PASS Assigned text exam author waits for the linked offer before acquiring the course row",
  );

  await actor(
    planner,
    `select public.set_account_roles_checked(${q(teacher)},array['management'],array['lecturer'])`,
  );
  assert.equal(await sql(`select private.lecturer_user(${q(teacher)})`), "f");
  const after = await view(invited.run);
  assert.equal(after.staffed, false);
  assert.equal(after.settings.sessions_confirmed, false);
  assert.ok(
    !after.prepared_days.some(({ lecturer_id }) => lecturer_id === teacher),
  );
  assert.ok(!after.responsible_people.some(({ id }) => id === teacher));
  assert.equal((await view(invited.run, teacher)).can_acknowledge, false);
  assert.equal(
    await sql(`select count(*) from private.course_prepared_days
    where course_run_id=${q(invited.run)} and lecturer_id=${q(teacher)}`),
    "1",
  );
  assert.equal(await saveTask(invited.run, null, values, 0, taskRequest), task);
  await assert.rejects(
    saveTask(invited.run, null, values, 0, randomUUID()),
    /22023/,
  );
  assert.equal(
    await saveTask(
      invited.run,
      task,
      { ...values, archived: true },
      1,
      randomUUID(),
    ),
    task,
  );
  assert.ok(!(await view(invited.run)).tasks.some(({ id }) => id === task));
  console.log(
    "PASS Role change removes current preparation while retaining the historical receipt and manager task cleanup",
  );

  const learner = randomUUID();
  await sql(`insert into auth.users(id,email,email_confirmed_at) values(${q(learner)},'fictional-learner@example.invalid',now());
      insert into public.user_roles(user_id,role) values(${q(learner)},'participant');`);
  const learnerId = await sql(
    `select luminovia_user_id from public.profiles where id=${q(learner)}`,
  );
  await actor(
    planner,
    `select public.request_company_participant_link(${q(invited.org)},${q(learnerId)},${q(randomUUID())})`,
  );
  const invitations = JSON.parse(
    await actor(learner, "select public.my_company_participant_invitations()"),
  );
  assert.equal(invitations.length, 1);
  await actor(
    learner,
    `select public.accept_company_participant_invitation(${q(invited.org)},${invitations[0].version},${q(randomUUID())})`,
  );
  await actor(
    planner,
    `select public.manage_course_enrolment(${q(invited.run)},${q(learner)},'enrolled')`,
  );
  await actor(
    planner,
    `select public.course_text_exam_action(${q(invited.run)},'publish',null,1,'{}')`,
  );
  await sql(`update private.course_text_exam_versions set opens_at=clock_timestamp()-interval '1 minute',closes_at=clock_timestamp()+interval '5 minutes'
    where run_id=${q(invited.run)} and revision=1`);
  await actor(
    learner,
    `select public.course_text_exam_action(${q(invited.run)},'submit',1,0,'{"answers":["Fictional answer"]}')`,
  );
  await sql(`update private.course_text_exam_versions set closes_at=clock_timestamp()-interval '1 second'
    where run_id=${q(invited.run)} and revision=1`);
  const review = {
    rows: [{ learner_id: learner, expected_revision: 0, points: [8] }],
  };
  assert.equal(
    await whileWriterWaits(
      fixture,
      `select 'held' from private.company_participant_memberships
      where organisation_id=${q(invited.org)} and user_id=${q(learner)} for update`,
      planner,
      `select public.course_text_exam_action(${q(invited.run)},'import_reviews',1,0,${q(JSON.stringify(review))}::jsonb)`,
      `select 'available' from public.course_enrolments
      where course_run_id=${q(invited.run)} and user_id=${q(learner)} for no key update nowait`,
    ),
    "1",
  );
  console.log(
    "PASS Reviewed text exam import pins company membership before enrolment",
  );

  const attendanceRun = randomUUID(),
    attendanceSlot = randomUUID();
  await sql(`insert into public.course_runs(id,template_id,organisation_id,published) select ${q(attendanceRun)},template_id,organisation_id,true
    from public.course_runs where id=${q(invited.run)};
    insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values
    (${q(attendanceSlot)},${q(attendanceRun)},now()-interval '2 hours',now()-interval '1 hour');`);
  await actor(
    planner,
    `select public.manage_course_enrolment(${q(attendanceRun)},${q(learner)},'enrolled')`,
  );
  const attendance = JSON.parse(
    await whileWriterWaits(
      fixture,
      `select 'held' from public.course_enrolments
      where course_run_id=${q(attendanceRun)} and user_id=${q(learner)} for update`,
      planner,
      `select public.save_course_session_attendance(${q(attendanceRun)},${q(attendanceSlot)},
      ${q(learner)},'present',null,null,'','',0)`,
    ),
  );
  assert.deepEqual(attendance, { status: "present", version: 1, minutes: 60 });
  console.log("PASS Internal attendance waits for the exact target enrolment");

  const timedRun = randomUUID(),
    peer = randomUUID();
  await sql(`insert into auth.users(id,email,email_confirmed_at) values(${q(peer)},'fictional-peer@example.invalid',now());
      insert into public.user_roles(user_id,role) values(${q(peer)},'participant');
      insert into public.course_runs(id,template_id,organisation_id,published) select ${q(timedRun)},template_id,organisation_id,true
      from public.course_runs where id=${q(invited.run)};
      insert into public.course_sessions(course_run_id,starts_at,ends_at) values
      (${q(timedRun)},now()+interval '2 hours',now()+interval '3 hours');`);
  const peerId = await sql(
    `select luminovia_user_id from public.profiles where id=${q(peer)}`,
  );
  await actor(
    planner,
    `select public.request_company_participant_link(${q(invited.org)},${q(peerId)},${q(randomUUID())})`,
  );
  const peerInvites = JSON.parse(
    await actor(peer, "select public.my_company_participant_invitations()"),
  );
  await actor(
    peer,
    `select public.accept_company_participant_invitation(${q(invited.org)},${peerInvites[0].version},${q(randomUUID())})`,
  );
  const enrol = (user, status) =>
    actor(
      planner,
      `select public.manage_course_enrolment(${q(timedRun)},${q(user)},${q(status)})`,
    );
  await enrol(learner, "enrolled");
  await enrol(peer, "enrolled");
  await actor(
    planner,
    `select public.set_course_exam_required(${q(timedRun)},true,0)`,
  );
  await actor(
    planner,
    `select public.save_course_exam_schedule(${q(timedRun)},'Fictional timed paper',now(),now()+interval '2 hours 5 minutes',now()+interval '2 hours 55 minutes',60,0)`,
  );
  assert.equal(
    await actor(
      planner,
      `select public.set_course_exam_extra_time(${q(timedRun)},${q(learner)},90,0)`,
    ),
    "1",
  );
  await enrol(learner, "removed");
  await sql(`update private.course_timed_exams set visible_from=now()-interval '3 hours',starts_at=now()-interval '2 hours',ends_at=now()-interval '30 minutes'
    where run_id=${q(timedRun)}`);
  assert.equal(
    await actor(
      planner,
      `select public.save_course_exam_grades(${q(timedRun)},${q(JSON.stringify({ [peer]: 80 }))}::jsonb,1,true)`,
    ),
    "t",
  );
  await enrol(learner, "enrolled");
  const gradeState = JSON.parse(
    await actor(learner, `select public.course_exam_state(${q(timedRun)})`),
  );
  assert.equal(gradeState.published, true);
  assert.equal(gradeState.open, false);
  assert.equal(gradeState.can_submit, false);
  console.log(
    "PASS Re-enrolment does not reopen a published PDF exam during a retained allowance",
  );
});
