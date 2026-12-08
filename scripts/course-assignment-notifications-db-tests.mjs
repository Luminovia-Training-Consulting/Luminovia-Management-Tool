/** Exercise first-publication assignment notices with current learner permissions. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("course_assignment_notices", async ({ sql, actor }) => {
  const [
    admin,
    learner,
    classmate,
    optedOut,
    removed,
    otherCourse,
    company,
    org,
    template,
    run,
    unrelatedRun,
    assignment,
  ] = Array.from({ length: 12 }, randomUUID);
  const participants = [learner, classmate, optedOut, removed, otherCourse];
  const people = [admin, company, ...participants];
  await sql(`
    insert into auth.users(id,email,email_confirmed_at) values
      ${people.map((id) => `(${q(id)},${q(id + "@example.invalid")},now())`).join(",")};
    insert into public.user_roles(user_id,role) values
      (${q(admin)},'admin'),(${q(company)},'client'),
      ${participants.map((id) => `(${q(id)},'participant')`).join(",")};
    insert into public.organisations(id,name) values (${q(org)},'Fictional publication company');
    insert into public.client_organisation_memberships(user_id,organisation_id)
      values (${q(company)},${q(org)});
    insert into public.course_templates(id,title,syllabus)
      values (${q(template)},'Fictional course','Fictional syllabus');
    insert into public.course_runs(id,template_id,organisation_id)
      values (${q(run)},${q(template)},${q(org)}),(${q(unrelatedRun)},${q(template)},${q(org)});
    insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by) values
      (${q(run)},${q(learner)},'enrolled',${q(admin)}),
      (${q(run)},${q(classmate)},'enrolled',${q(admin)}),
      (${q(run)},${q(optedOut)},'enrolled',${q(admin)}),
      (${q(run)},${q(removed)},'removed',${q(admin)}),
      (${q(unrelatedRun)},${q(otherCourse)},'enrolled',${q(admin)});
    update private.notification_preferences set job_updates = false where user_id = ${q(optedOut)};
    update private.delivery_preferences set email_enabled = true where user_id = ${q(learner)};
    update private.push_configuration set enabled = true;
    insert into private.push_subscriptions(user_id,endpoint,p256dh,auth_secret,device_token,label)
      values (${q(learner)},'https://fcm.googleapis.com/assignment-notice/fixture','fixture','fixture',gen_random_uuid(),'Fictional device');
  `);
  for (const participant of participants) {
    const link = randomUUID();
    await sql(`
      insert into private.company_participant_link_requests(id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
        select ${q(link)},${q(org)},${q(admin)},${q(randomUUID())},luminovia_user_id,id,'accepted',now() + interval '2 days'
        from public.profiles where id=${q(participant)};
      insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)
        values (${q(org)},${q(participant)},'active',${q(link)},${q(admin)},now());
    `);
  }
  const rpc = async (id, name, args = []) =>
    JSON.parse(
      await actor(id, `select to_jsonb(public.${name}(${args.join(",")}))`),
    );
  const action = (command, input, version, id = assignment, author = admin) =>
    rpc(author, "course_assignment_action", [
      q(run),
      q(id),
      q(command),
      q(JSON.stringify(input)),
      version,
    ]);
  const kind = "course_assignment_published";
  const inbox = async (id) =>
    (await rpc(id, "notification_inbox")).items.filter(
      (item) => item.kind === kind,
    );
  const stored = async (id = assignment) =>
    JSON.parse(
      await sql(`
    select coalesce(jsonb_agg(jsonb_build_object('id',id,'user_id',user_id,'read_at',read_at,'created_at',created_at)
      order by user_id),'[]'::jsonb) from public.notifications
    where kind = ${q(kind)} and resource_id = ${q(id)};
  `),
    );
  const definition = {
    title: "Fictional practical assignment",
    instructions: "Instructions belong to the course workspace.",
    due_at: new Date(Date.now() + 60 * 60 * 1000).toISOString(),
    max_attempts: 1,
    rubric: [
      {
        label: "Evidence quality",
        levels: [
          { label: "Missing", points: 0 },
          { label: "Complete", points: 8 },
        ],
      },
    ],
  };
  await rpc(admin, "set_company_premium", [
    q(org),
    "true",
    "0",
    q(randomUUID()),
  ]);

  await action("save", definition, 0);
  await assert.rejects(action("publish", {}, 1, assignment, learner), /42501/);
  await assert.rejects(action("publish", {}, 0), /PT409/);
  assert.deepEqual(await stored(), []);
  console.log(
    "PASS drafts, an unauthorized publish and a stale publish have no inbox side effects",
  );

  await action("publish", {}, 1);
  const notices = await stored();
  assert.deepEqual(
    notices.map((notice) => notice.user_id),
    [learner, classmate].sort(),
  );
  for (const recipient of [learner, classmate]) {
    const [item, extra] = await inbox(recipient);
    assert.equal(extra, undefined);
    assert.equal(item.title, definition.title);
    assert.equal(
      item.href,
      `/courses/${run}/workspace?assignment=${assignment}#course-submissions`,
    );
    assert.equal(item.read_at, null);
    const serialized = JSON.stringify(item);
    assert.equal(serialized.includes(definition.instructions), false);
    assert.equal(serialized.includes(definition.rubric[0].label), false);
  }
  for (const excluded of [admin, company, optedOut, removed, otherCourse])
    assert.deepEqual(await inbox(excluded), []);
  assert.equal(
    await sql(`select (
      select count(*) from private.notification_email_outbox queue join public.notifications notice on notice.id = queue.notification_id
      where notice.kind = ${q(kind)}) + (
      select count(*) from private.notification_push_outbox queue join public.notifications notice on notice.id = queue.notification_id
      where notice.kind = ${q(kind)});
  `),
    "0",
  );
  assert.equal(
    await sql(
      `select private.notification_delivery_allowed(${q(learner)},${q(kind)},${q(assignment)});`,
    ),
    "f",
  );
  console.log(
    "PASS publication notifies only opted-in current learners with a scoped in-app title and no external delivery",
  );

  const [learnerNotice] = await inbox(learner);
  await rpc(learner, "mark_notifications", [
    `array[${q(learnerNotice.id)}]::uuid[]`,
    "null",
    "true",
  ]);
  const storedReadState = await stored();
  assert.ok(storedReadState.find((item) => item.user_id === learner).read_at);
  await action("publish", {}, 1);
  await action(
    "save",
    { ...definition, title: "Fictional revised assignment" },
    1,
  );
  assert.equal((await inbox(learner))[0].title, definition.title);
  await action("publish", {}, 2);
  assert.deepEqual(await stored(), storedReadState);
  assert.equal((await inbox(learner))[0].title, "Fictional revised assignment");
  console.log(
    "PASS retries and publishing a new revision preserve the original notice, read state and published-title boundary",
  );

  const secondAssignment = randomUUID();
  await sql(`update private.notification_preferences set job_updates = false where user_id = ${q(learner)};
    update private.notification_preferences set job_updates = true where user_id = ${q(optedOut)};`);
  await action("save", definition, 0, secondAssignment);
  await action("publish", {}, 1, secondAssignment);
  assert.deepEqual(
    (await stored(secondAssignment)).map((item) => item.user_id),
    [classmate, optedOut].sort(),
  );
  assert.equal((await inbox(learner)).length, 1);
  assert.equal((await inbox(optedOut)).length, 1);
  await sql(`update public.course_enrolments set status = 'removed'
    where course_run_id = ${q(run)} and user_id = ${q(learner)};`);
  assert.deepEqual(await inbox(learner), []);
  assert.deepEqual(await stored(), storedReadState);
  assert.equal((await inbox(classmate)).length, 2);
  console.log(
    "PASS future publications follow current preferences and revocation immediately hides the retained original notice",
  );
});
