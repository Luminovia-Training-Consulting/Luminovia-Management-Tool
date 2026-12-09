/** Check portable linked location through the normal SQL offer editors and import APIs. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("course_json_offer_location", async ({ actor, sql }) => {
  const [admin, organisation] = Array.from({ length: 2 }, randomUUID);
  await sql(`insert into auth.users(id) values (${q(admin)});
    insert into public.user_roles(user_id,role) values (${q(admin)},'admin');
    insert into public.organisations(id,name) values (${q(organisation)},'Fictional JSON venues');`);

  const json = (value) => `${q(JSON.stringify(value))}::jsonb`;
  const rpc = (name, args) =>
    actor(
      admin,
      `set local request.path=${q(`/rpc/${name}`)};set local request.method='POST';
      select public.require_portal_access();select to_jsonb(public.${name}(${args}));`,
      "aal2",
    ).then(JSON.parse);
  const load = (value, { publish = false, request = randomUUID() } = {}) =>
    rpc(
      "import_course_json",
      `${q(request)},${q(organisation)},${json(value)},${publish}`,
    );
  const dump = (job) =>
    rpc("course_json_export", `null,null,${q(job)},false,false,false`);
  const snapshot = (job) => rpc("job_direct_edit_snapshot", q(job));
  const edit = async (job, location) => {
    const current = await snapshot(job);
    return rpc(
      "manage_job_offer",
      `${q(job)},'edit',${current.version},${q(randomUUID())},${json({ location })}`,
    );
  };
  const venueState = (job) =>
    sql(`select job.location || '|' || run.venue
    from public.jobs job join public.course_runs run on run.id=job.course_run_id where job.id=${q(job)}`);
  const jobCount = () => sql("select count(*) from public.jobs");
  const runCount = () => sql("select count(*) from public.course_runs");
  const packageFor = (day) => ({
    format: "luminovia.course",
    version: 1,
    course: { title: "Fictional onsite JSON course" },
    run: {
      delivery_type: "onsite",
      time_zone: "Australia/Brisbane",
      venue: "Fictional course building",
      sessions: [
        {
          starts_at: `2069-01-${day}T08:30:00+10:00`,
          ends_at: `2069-01-${day}T11:00:00+10:00`,
        },
      ],
    },
    offer: {
      linked_course: true,
      audience: "marketplace",
      terms: "Fictional original onsite terms",
      requires_contract: false,
      pricing: {
        basis: "gross",
        amount: 600,
        total_amount: 600,
        rate_unit: "fixed_total",
        currency: "AUD",
        platform_percent: 36.5,
      },
    },
  });

  const legacy = await load(packageFor("03"));
  assert.equal(
    await venueState(legacy.job_id),
    "Fictional course building|Fictional course building",
  );
  await edit(legacy.job_id, "Fictional assignment entrance, Room 6");
  assert.equal(
    await venueState(legacy.job_id),
    "Fictional assignment entrance, Room 6|Fictional course building",
  );
  const manifest = await dump(legacy.job_id);
  assert.equal(manifest.run.venue, "Fictional course building");
  assert.equal(
    manifest.offer.location,
    "Fictional assignment entrance, Room 6",
  );
  const request = randomUUID();
  const published = await load(manifest, { publish: true, request });
  assert.deepEqual(await load(manifest, { publish: true, request }), published);
  assert.equal(
    await venueState(published.job_id),
    "Fictional assignment entrance, Room 6|Fictional course building",
  );
  assert.equal((await snapshot(published.job_id)).fields.status, "published");
  assert.equal(
    (await dump(published.job_id)).offer.location,
    manifest.offer.location,
  );
  assert.equal(
    await sql(`select count(*) from public.job_sessions slot
    join public.course_sessions course on course.id=slot.course_session_id
    where slot.job_id=${q(published.job_id)} and course.course_run_id=${q(published.course_run_id)}
      and (slot.starts_at,slot.ends_at)=(course.starts_at,course.ends_at)`),
    "1",
  );

  const blankPackage = packageFor("04");
  blankPackage.offer.location = "";
  const blank = await load(blankPackage);
  assert.equal(await venueState(blank.job_id), "|Fictional course building");
  assert.equal((await dump(blank.job_id)).offer.location, "");
  const inheritedPackage = packageFor("08");
  inheritedPackage.offer.location = inheritedPackage.run.venue;
  const inherited = await load(inheritedPackage);
  assert.equal(
    await sql(`select count(*) from public.audit_events
    where action='job.lifecycle.edit' and resource_id=${q(inherited.job_id)}`),
    "0",
  );
  console.log(
    "PASS Linked onsite location round trips separately from the course venue, including blank and legacy omission",
  );

  const unsafeValues = [
    "https://example.invalid/fictional-meeting",
    "www.example.invalid/fictional-room",
    "data:text/plain,fictional-entry",
    "Fictional room, Passwort: synthetic-example",
    "Fictional room, PIN 1234",
  ];
  const counts = await Promise.all([jobCount(), runCount()]);
  for (const unsafe of unsafeValues) {
    const invalid = packageFor("05");
    invalid.offer.location = unsafe;
    await assert.rejects(
      () => load(invalid),
      /course_json_offer_location_invalid/,
    );
    delete invalid.offer.location;
    invalid.run.venue = unsafe;
    await assert.rejects(() => load(invalid), /Invalid course schedule/);
    // Historical records remain editable under the ordinary rules, while
    // portable manifests suppress their unsafe free-text location.
    await edit(legacy.job_id, unsafe);
    await sql(
      `update public.course_runs set venue=${q(unsafe)} where id=${q(legacy.course_run_id)}`,
    );
    const redacted = await dump(legacy.job_id);
    assert.equal(redacted.offer.location, undefined);
    assert.equal(redacted.run.venue, undefined);
  }
  const wrongType = packageFor("05");
  wrongType.offer.location = null;
  await assert.rejects(
    () => load(wrongType),
    /course_json_offer_location_invalid/,
  );
  const standalone = packageFor("05");
  standalone.offer.linked_course = false;
  standalone.offer.location = "Fictional standalone place";
  await assert.rejects(
    () => load(standalone),
    /course_json_offer_location_invalid/,
  );
  delete standalone.offer.location;
  const online = packageFor("06");
  online.run.delivery_type = "online";
  delete online.run.venue;
  online.offer.location = "Fictional online place";
  await assert.rejects(
    () => load(online),
    /course_json_offer_location_invalid/,
  );
  assert.deepEqual(await Promise.all([jobCount(), runCount()]), counts);
  delete online.offer.location;
  const standaloneJob = await load(standalone);
  const exportedStandalone = await dump(standaloneJob.job_id);
  assert.equal(exportedStandalone.run.venue, standalone.run.venue);
  assert.equal(exportedStandalone.offer.location, undefined);
  await edit(standaloneJob.job_id, "Fictional standby room, Meeting ID 1234");
  assert.equal((await dump(standaloneJob.job_id)).run.venue, undefined);
  const onlineJob = await load(online);
  await edit(onlineJob.job_id, "Fictional online location only kept locally");
  assert.equal((await dump(onlineJob.job_id)).offer.location, undefined);
  console.log(
    "PASS Portable locations omit legacy credentials and reject unsafe input without partial writes",
  );

  const newRunPackage = packageFor("07");
  const { offer, ...courseOnly } = newRunPackage;
  const existing = await load(courseOnly);
  const plan = (operation) =>
    rpc(
      "platform_json_plan",
      `${json({
        format: "luminovia.platform.plan",
        version: 1,
        operations: [operation],
      })},${q(randomUUID())},true`,
    );
  const read = await plan({
    key: "course",
    kind: "course_run",
    action: "read",
    id: existing.course_run_id,
  });
  const create = await plan({
    key: "assignment",
    kind: "job",
    action: "create",
    values: {
      organisation_id: organisation,
      run_id: existing.course_run_id,
      run_revision: read.results[0].revision,
      offer: { ...offer, location: "Fictional platform venue" },
    },
  });
  assert.equal(
    await venueState(create.results[0].id),
    "Fictional platform venue|Fictional course building",
  );
  console.log(
    "PASS Platform plan creates a linked offer with a separate onsite location on the reviewed existing run",
  );
});
