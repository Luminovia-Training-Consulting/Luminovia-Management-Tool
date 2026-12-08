/** Verify course delivery inheritance, venue snapshots and sensitive projections in PostgreSQL. */
import { takeoverLecturerFixtures } from "./testing/takeover-fixtures.mjs";
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql, withTestDatabase } from "./testing/database.mjs";

const ids = Object.fromEntries(
  [
    "admin",
    "lecturer",
    "learner",
    "unassigned",
    "association",
    "org",
    "other",
    "template",
    "run",
    "one",
    "two",
    "job",
    "slot",
  ].map((key) => [key, randomUUID()]),
);
const id = (key) => quoteSql(ids[key]);
const wire = (value) => `${quoteSql(JSON.stringify(value))}::jsonb`;
const publicVenue = {
  name: "Training Hall",
  city: "Brisbane",
  country: "Australia",
  time_zone: "Australia/Brisbane",
  room: "A",
};
await withTestDatabase("training_delivery", async ({ sql, actor }) => {
  await sql(`
    insert into auth.users(id,email,email_confirmed_at) values
      (${id("admin")},'delivery-admin@example.invalid', now()),(${id("lecturer")},'delivery-lecturer@example.invalid', now()),
      (${id("learner")},'delivery-learner@example.invalid', now()),(${id("unassigned")},'delivery-unassigned@example.invalid', now());
    insert into public.user_roles(user_id,role) values (${id("admin")},'admin'),(${id("lecturer")},'lecturer'),
      (${id("learner")},'participant'),(${id("unassigned")},'participant');
    insert into public.organisations(id,name) values (${id("org")},'Example Training'),(${id("other")},'Other training');
    insert into public.course_templates(id,title) values (${id("template")},'Fictional course');
    insert into public.course_runs(id,template_id,organisation_id) values (${id("run")},${id("template")},${id("org")});
    insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values
      (${id("one")},${id("run")},now()+interval '1 day',now()+interval '1 day 1 hour'),
      (${id("two")},${id("run")},now()+interval '2 days',now()+interval '2 days 1 hour');
  `);
  await takeoverLecturerFixtures(sql, [ids.lecturer]);
  const call = (statement, who = "admin") =>
    actor(ids[who], `select ${statement}`, "aal2");
  const venueInput = (details, is_default = false) =>
    wire({ details, archived: false, is_default });
  const createVenue = (org, details) =>
    call(
      `public.save_training_venue(${id(org)},null,0,${venueInput(details, true)})`,
    );
  const first = await createVenue("org", publicVenue);
  const foreign = await createVenue("other", {
    ...publicVenue,
    name: "Foreign",
  });
  const save = (
    revision,
    defaults,
    overrides_enabled = false,
    overrides = {},
  ) =>
    call(
      `public.save_training_delivery(${id("run")},${revision},${wire({ defaults, overrides_enabled, overrides })})`,
    ).then(JSON.parse);
  const room = {
    mode: "hybrid",
    venue_id: first,
    meeting_platform: "teams",
    meeting_url: "https://meet.example.invalid/course",
    meeting_access: "private test access",
  };
  await assert.rejects(save(0, { ...room, venue_id: foreign }), /22023/);
  await assert.rejects(
    call(`public.training_venue_directory(${id("org")})`, "lecturer"),
    /42501/,
  );
  await assert.rejects(createVenue("org", publicVenue), /23505/);
  const draft = await save(0, room, true, { [ids.two]: { mode: "online" } });
  assert.equal(draft.mode, "mixed");
  assert.equal(draft.sessions[1].effective.meeting_url, room.meeting_url);
  const paused = await save(1, room, false);
  assert.equal(paused.mode, "hybrid");
  assert.equal(paused.sessions[1].override.mode, "online");
  await assert.rejects(save(1, room, true), /PT409/);
  await call(
    `public.save_training_venue(${id("org")},${quoteSql(first)},1,${venueInput({ ...publicVenue, city: "Logan" })})`,
  );
  const resumed = await save(2, room, true);
  assert.equal(resumed.sessions[0].effective.venue.city, "Brisbane");
  assert.equal(resumed.mode, "mixed");
  await save(3, { ...room, meeting_url: null }, true);
  await assert.rejects(
    sql(`update public.course_runs set published=true where id=${id("run")}`),
    /Complete each effective delivery/,
  );
  await save(4, room, true);
  await sql(`
    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,amount,currency,rate_unit,total_amount,terms,created_by)
    values (${id("job")},${id("run")},'Fictional offer','Example Training','online',60,'AUD','fixed_total',60,'Fictional terms',${id("admin")});
    insert into public.job_sessions(id,job_id,course_session_id,starts_at,ends_at)
      select ${id("slot")},${id("job")},id,starts_at,ends_at from public.course_sessions where id=${id("one")};
    update public.jobs set status='published' where id=${id("job")};
  `);
  const preview = JSON.parse(
    await call(`public.training_offer_delivery(${id("job")})`, "lecturer"),
  );
  assert.deepEqual(preview, {
    mode: "hybrid",
    locations: [{ city: "Brisbane", country: "Australia" }],
  });
  const marketplace = (mode) =>
    call(
      `public.job_discovery(${wire({ delivery: mode })},null,30)`,
      "lecturer",
    ).then(JSON.parse);
  const matched = await marketplace("hybrid");
  assert.equal(
    matched.items.find(({ id }) => id === ids.job).delivery_summary.mode,
    "hybrid",
  );
  assert.equal(
    (await marketplace("online")).items.some(({ id }) => id === ids.job),
    false,
  );
  await assert.rejects(save(5, room), /PT409/);
  const accepted = JSON.parse(
    await call(
      `public.claim_job(${id("job")},${quoteSql(randomUUID())},1)`,
      "lecturer",
    ),
  );
  assert.equal(accepted.status, "confirmed");
  const snapshot = JSON.parse(
    await sql(
      `select sessions from private.training_assignment_delivery where claim_id=${quoteSql(accepted.claim_id)}`,
    ),
  );
  assert.equal(snapshot[0].config.venue.city, "Brisbane");
  assert.equal(snapshot[0].config.mode, "hybrid");
  const detail = JSON.parse(
    await call(`public.training_delivery_view(${id("run")})`, "lecturer"),
  );
  assert.equal(detail.sessions[0].effective.meeting_url, room.meeting_url);
  assert.equal(detail.sessions[1].effective.meeting_url, null);
  // Standard learners can read logistics for their own course with Premium disabled.
  await sql(`
    insert into private.company_participant_link_requests(
      id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
    values(${id("association")},${id("org")},${id("admin")},${quoteSql(randomUUID())},
      (select luminovia_user_id from public.profiles where id=${id("learner")}),
      ${id("learner")},'accepted',now()+interval '14 days');
    insert into private.company_participant_memberships(
      organisation_id,user_id,status,link_request_id,invited_by,joined_at,version)
    values(${id("org")},${id("learner")},'active',${id("association")},${id("admin")},now(),1);
    insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
    values(${id("run")},${id("learner")},'enrolled',${id("admin")});
  `);
  assert.equal(
    await sql(`select private.company_premium_enabled(${id("org")})::text`),
    "false",
  );
  const standard = JSON.parse(
    await call(`public.training_delivery_view(${id("run")})`, "learner"),
  );
  assert.equal(standard.can_edit, false);
  assert.equal(standard.defaults, null);
  assert.equal(standard.sessions[0].effective.meeting_url, room.meeting_url);
  assert.equal(standard.sessions[0].effective.venue.city, publicVenue.city);
  const deliveryRead = (who, course, method = "GET") => actor(ids[who], `
    set local request.path='/rpc/training_delivery_view';
    set local request.method=${quoteSql(method)};
    set local request.headers='{"accept-profile":"public","content-profile":"public"}';
    select public.require_portal_access();
    select public.training_delivery_view(${quoteSql(course)});
  `).then(JSON.parse);
  for (const method of ["GET", "HEAD", "POST"])
    assert.deepEqual(await deliveryRead("learner", ids.run, method), standard);

  const ended = randomUUID();
  await sql(`insert into public.course_runs(id,template_id,organisation_id)
      values (${quoteSql(ended)},${id("template")},${id("org")});
    insert into public.course_sessions(course_run_id,starts_at,ends_at)
      values (${quoteSql(ended)},now()+interval '1 day',now()+interval '1 day 1 hour');`);
  await call(`public.save_training_delivery(${quoteSql(ended)},0,${wire({
    defaults: room, overrides_enabled: false, overrides: {},
  })})`);
  await sql(`update public.course_runs set published=true where id=${quoteSql(ended)};
    insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
      values(${quoteSql(ended)},${id("learner")},'completed',${id("admin")});
    update public.course_sessions set starts_at=now()-interval '2 days',ends_at=now()-interval '1 day'
      where course_run_id=${quoteSql(ended)};`);
  const archivedDetails = (await deliveryRead("learner", ended)).sessions[0].effective;
  assert.equal(archivedDetails.venue.city, "Logan");
  assert.equal(archivedDetails.meeting_url, null);
  assert.equal(archivedDetails.meeting_access, null);
  assert.equal((await deliveryRead("admin", ended)).sessions[0].effective.meeting_url, room.meeting_url);
  await assert.rejects(
    call(`public.training_delivery_view(${id("run")})`, "unassigned"),
    /42501/,
  );
  await sql(
    `update public.course_enrolments set status='removed' where course_run_id=${id("run")} and user_id=${id("learner")}`,
  );
  await assert.rejects(
    call(`public.training_delivery_view(${id("run")})`, "learner"),
    /42501/,
  );
  console.log(
    "PASS foreign venues, scoped metadata, explicit inheritance, revision conflicts, retained venue snapshots, publication checks and Standard learner access",
  );
});
