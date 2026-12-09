/** Exercise JSON calendar commands on real PostgreSQL with fictional actor data. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";
import { takeoverLecturerFixtures } from "./testing/takeover-fixtures.mjs";

await withTestDatabase("calendar_json_commands", async ({ sql, actor }) => {
  const identities = [
    [randomUUID(), "admin"],
    [randomUUID(), "management"],
    [randomUUID(), "lecturer"],
    [randomUUID(), "participant"],
  ];
  const [[admin], [management], [lecturer], [participant]] = identities;
  await sql(`
    insert into auth.users(id,email,email_confirmed_at) values
      ${identities.map(([id]) => `(${q(id)},${q(id + "@example.invalid")},now())`).join(",")};
    insert into public.user_roles(user_id,role) values
      ${identities.map(([id, role]) => `(${q(id)},${q(role)})`).join(",")};
  `);
  await takeoverLecturerFixtures(sql, [lecturer]);

  const from = "2064-03-01T00:00:00Z";
  const to = "2064-04-04T00:00:00Z";
  const dates = {
    starts_at: "2064-03-30T01:30:00+01:00",
    ends_at: "2064-03-30T04:30:00+02:00",
    time_zone: "Europe/Berlin",
  };
  const secret = "Fictional private detail";
  const meeting = "https://meeting.example.invalid/private-session";
  const personalValues = {
    ...dates,
    title: "Fictional personal appointment",
    description: secret,
    meeting_url: meeting,
  };
  const create = (values) => ({ action: "create", values });
  const update = (id, version, values) => ({
    action: "update",
    id,
    expected_version: version,
    values,
  });
  const lifecycle = (action, id, version) => ({
    action,
    id,
    expected_version: version,
  });
  const rpc = (who, query) => actor(who, `select to_jsonb(public.${query})`, "aal2").then(JSON.parse);
  const snapshot = (who, scope, rangeStart = from, rangeEnd = to) =>
    rpc(who, `json_calendar_snapshot(${q(scope)},${q(rangeStart)},${q(rangeEnd)})`);
  const apply = (who, scope, operations, request = randomUUID()) => {
    const body = { format: "luminovia.calendar.commands", version: 1, scope, operations };
    return rpc(who, `apply_json_calendar_commands(${q(request)},${q(JSON.stringify(body))}::jsonb)`);
  };

  // Authenticated wrappers scope even administrative actors to their own records.
  await assert.rejects(
    sql(`begin;set local role anon;select public.json_calendar_snapshot('personal',${q(from)},${q(to)});commit;`),
    /42501/,
  );
  for (const scope of ["availability", "global"]) {
    await assert.rejects(snapshot(participant, scope), /42501/);
    await assert.rejects(apply(participant, scope, [create(personalValues)]), /42501/);
  }
  await assert.rejects(snapshot(lecturer, "personal", from, "2065-01-01T00:00:00Z"), /22023/);
  const personalRequest = randomUUID();
  const created = await apply(lecturer, "personal", [create(personalValues)], personalRequest);
  const [{ id: eventId }] = created.results;
  assert.deepEqual(created, {
    scope: "personal",
    results: [{ action: "create", id: eventId, version: 1 }],
  });
  assert.deepEqual(await apply(lecturer, "personal", [create(personalValues)], personalRequest), created);
  await assert.rejects(
    apply(lecturer, "personal", [create({ ...personalValues, title: "Different input" })], personalRequest),
    /Calendar request conflict/,
  );
  const privateSnapshot = await snapshot(lecturer, "personal");
  assert.equal(privateSnapshot.format, "luminovia.calendar.snapshot");
  assert.equal(privateSnapshot.version, 1);
  assert.equal(privateSnapshot.items.length, 1);
  const [booked] = privateSnapshot.items;
  assert.equal(booked.id, eventId);
  assert.equal(booked.description, secret);
  assert.equal(booked.meeting_url, meeting);
  assert.equal(booked.time_zone, "Europe/Berlin");
  assert.equal(new Date(booked.starts_at).toISOString(), "2064-03-30T00:30:00.000Z");
  assert.equal(new Date(booked.ends_at).toISOString(), "2064-03-30T02:30:00.000Z");
  assert.equal(booked.user_id, undefined);
  assert.equal(booked.recurrence_series_id, undefined);
  assert.deepEqual((await snapshot(lecturer, "personal", dates.ends_at, to)).items, []);
  assert.deepEqual((await snapshot(admin, "personal")).items, []);
  await assert.rejects(apply(admin, "personal", [update(eventId, 1, { title: "Cross actor" })]), /42501/);
  await assert.rejects(apply(lecturer, "personal", [create({ ...personalValues, user_id: admin })]), /22023/);
  await assert.rejects(apply(lecturer, "personal", [create({ ...personalValues, starts_at: "2064-03-30T01:30:00" })]), /22023/);
  await assert.rejects(apply(lecturer, "personal", [create({ ...personalValues, time_zone: "Invalid/Zone" })]), /22023/);
  await assert.rejects(apply(lecturer, "personal", [create({ ...personalValues, meeting_url: "http://example.invalid" })]), /22023/);
  assert.equal(
    await sql(`select strpos(result::text,${q(secret)}) from private.calendar_json_command_receipts where actor_id=${q(lecturer)}`),
    "0",
  );

  // Existing GUI writes advance the same revision. Competing JSON writers on a
  // reviewed version can produce exactly one committed change.
  await actor(lecturer, `update public.personal_events set title='Ordinary calendar edit' where id=${q(eventId)}`, "aal2");
  await assert.rejects(apply(lecturer, "personal", [update(eventId, 1, { title: "Stale edit" })]), /40001/);
  const racing = await Promise.allSettled([
    apply(lecturer, "personal", [update(eventId, 2, { title: "Concurrent change A" })]),
    apply(lecturer, "personal", [update(eventId, 2, { title: "Concurrent change B" })]),
  ]);
  assert.equal(racing.filter(({ status }) => status === "fulfilled").length, 1);
  assert.match(racing.find(({ status }) => status === "rejected").reason.message, /40001/);
  const [retained] = (await snapshot(lecturer, "personal")).items;
  assert.equal(retained.version, 3);
  assert.equal(retained.description, secret);
  assert.equal(retained.starts_at, booked.starts_at);

  // A later forbidden or conflicting operation rolls back earlier writes.
  await assert.rejects(
    apply(lecturer, "personal", [create(personalValues), lifecycle("delete", randomUUID(), 1)]),
    /42501/,
  );
  assert.equal((await snapshot(lecturer, "personal")).items.length, 1);
  const lesson = {
    starts_at: "2064-03-31T08:00:00+02:00",
    ends_at: "2064-03-31T09:00:00+02:00",
  };
  const job = await rpc(admin, `create_job(${q(JSON.stringify({
    title: "Fictional conflict fixture",
    customer_name: "Fictional calendar customer",
    delivery_type: "online",
    status: "published",
    amount: 100,
    total_amount: 100,
    currency: "EUR",
    rate_unit: "fixed_total",
    terms: "Fictional calendar fixture terms",
    sessions: [lesson],
  }))}::jsonb)`);
  const claim = await rpc(lecturer, `claim_job(${q(job)},${q(randomUUID())},1)`);
  assert.equal(claim.status, "confirmed");
  await assert.rejects(
    apply(lecturer, "personal", [update(eventId, 3, { title: "Do not retain" }), create({ ...personalValues, ...lesson })]),
    /23P01/,
  );
  assert.equal((await snapshot(lecturer, "personal")).items[0].version, 3);

  const deleteRequest = randomUUID();
  const deleted = await apply(lecturer, "personal", [lifecycle("delete", eventId, 3)], deleteRequest);
  assert.deepEqual(deleted.results, [{ action: "delete", id: eventId, version: null }]);
  assert.deepEqual(
    await apply(lecturer, "personal", [lifecycle("delete", eventId, 3)], deleteRequest),
    deleted,
  );
  assert.deepEqual((await snapshot(lecturer, "personal")).items, []);

  // Availability keeps native lifecycle and sharing. Management gets no other
  // person's notes through the JSON interface even after explicit sharing.
  const nextDates = {
    starts_at: "2064-04-01T12:00:00+10:00",
    ends_at: "2064-04-01T15:00:00+10:00",
    time_zone: "Australia/Brisbane",
  };
  const window = await apply(lecturer, "availability", [
    create({ ...nextDates, kind: "unavailable", share_with_management: true, notes: secret }),
  ]);
  const [{ id: availabilityId }] = window.results;
  const [availability] = (await snapshot(lecturer, "availability")).items;
  assert.equal(availability.notes, secret);
  assert.equal(availability.share_with_management, true);
  assert.equal(availability.time_zone, "Australia/Brisbane");
  assert.equal(new Date(availability.starts_at).toISOString(), "2064-04-01T02:00:00.000Z");
  assert.deepEqual((await snapshot(management, "availability")).items, []);
  const shared = await rpc(management, `shared_availability(${q(from)},${q(to)})`);
  const sharedWindow = shared.find(({ id }) => id === availabilityId);
  assert.ok(sharedWindow);
  assert.equal(sharedWindow.notes, undefined);
  await assert.rejects(apply(admin, "availability", [update(availabilityId, 1, { notes: "cross actor" })]), /42501/);
  const revised = await apply(lecturer, "availability", [update(availabilityId, 1, { notes: "Revised" })]);
  assert.equal(revised.results[0].version, 2);
  await assert.rejects(apply(lecturer, "availability", [lifecycle("delete", availabilityId, 1)]), /40001/);
  await apply(lecturer, "availability", [lifecycle("delete", availabilityId, 2)]);
  assert.deepEqual((await snapshot(lecturer, "availability")).items, []);

  // Global scope reuses the full versioned publishing workflow, while public
  // readers retain their separate published-only endpoint.
  const draft = await apply(management, "global", [create({ ...dates, title: "Fictional global appointment", link_url: meeting })]);
  const [{ id: globalId }] = draft.results;
  const globalSnapshot = () => snapshot(management, "global").then(({ items }) => items[0]);
  const publicGlobals = () => rpc(lecturer, `global_calendar_events(${q(from)},${q(to)},false)`).then(({ items }) => items);
  assert.equal((await globalSnapshot()).published, false);
  assert.equal((await globalSnapshot()).archived, false);
  assert.deepEqual(await publicGlobals(), []);
  const published = await apply(management, "global", [lifecycle("publish", globalId, 1)]);
  assert.equal(published.results[0].version, 2);
  assert.equal((await publicGlobals())[0].id, globalId);
  const { id, version, published: publishedState, archived, ...currentGlobal } = await globalSnapshot();
  assert.equal(publishedState, true);
  assert.equal(archived, false);
  const unchanged = await apply(management, "global", [update(id, version, currentGlobal)]);
  assert.equal(unchanged.results[0].version, 2);
  assert.equal((await globalSnapshot()).published, true);
  await assert.rejects(apply(management, "global", [lifecycle("delete", globalId, 2)]), /22023/);
  const rewritten = await apply(management, "global", [update(globalId, 2, { title: "Revised global title" })]);
  assert.equal(rewritten.results[0].version, 3);
  assert.equal((await globalSnapshot()).published, false);
  assert.deepEqual(await publicGlobals(), []);
  await apply(management, "global", [lifecycle("archive", globalId, 3)]);
  assert.equal((await globalSnapshot()).archived, true);
  await apply(management, "global", [lifecycle("recover", globalId, 4)]);
  assert.equal((await globalSnapshot()).archived, false);
  assert.equal((await globalSnapshot()).published, false);
  await sql(`update public.profiles set active = false where id = ${q(lecturer)}`);
  await assert.rejects(apply(lecturer, "personal", [create(personalValues)], personalRequest), /42501/);
  console.log("Calendar JSON scope, versions, retries, rollback and native lifecycle verified.");
});
