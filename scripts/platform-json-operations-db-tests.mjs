/** Exercise native permission, revision and privacy boundaries of platform operations JSON. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("platform_json_operations", async ({ sql, actor }) => {
  const identities = [
    [randomUUID(), "admin"],
    [randomUUID(), "management"],
    [randomUUID(), "lecturer"],
  ];
  const [[admin], [management], [lecturer]] = identities;
  const [
    company,
    foreign,
    contact,
    foreignContact,
    template,
    run,
    today,
    later,
  ] = Array.from({ length: 8 }, randomUUID);
  const title = "Fictional JSON training hall";
  const location = {
    name: title,
    country: "DE",
    city: "Berlin",
    time_zone: "Europe/Berlin",
  };
  const entryCode = "PRIVATE-VENUE-CODE";
  const meetingAccess = "PRIVATE-MEETING-ACCESS";
  const presetNotes = "PRIVATE-TEACHING-NOTES";
  const meeting =
    "https://meet.example.invalid/class?token=fictional-private-token";
  await sql(`
    insert into auth.users(id,email,email_confirmed_at) values
      ${identities.map(([id]) => `(${q(id)},${q(id + "@example.invalid")},now())`).join(",")};
    insert into public.user_roles(user_id,role) values
      ${identities.map(([id, role]) => `(${q(id)},${q(role)})`).join(",")};
    insert into public.organisations(id,name) values
      (${q(company)},'Fictional local company'),(${q(foreign)},'Fictional other company');
    insert into public.organisation_contacts(id,organisation_id,name,email)
      values(${q(contact)},${q(company)},'Fictional contact','contact@example.invalid'),
      (${q(foreignContact)},${q(foreign)},'Unrelated contact','other@example.invalid');
    insert into public.course_templates(id,title) values(${q(template)},'Fictional platform operations');
    insert into public.course_runs(id,template_id,organisation_id) values(${q(run)},${q(template)},${q(company)});
    insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values
      (${q(today)},${q(run)},now()+interval '1 day',now()+interval '1 day 1 hour'),
      (${q(later)},${q(run)},now()+interval '2 days',now()+interval '2 days 1 hour');
  `);
  const literal = (value) => (value === null ? "null" : q(value));
  const json = (value) => `${q(JSON.stringify(value))}::jsonb`;
  const callSql = (action, kind, id = null, revision = null, values = {}) =>
    `select private.platform_json_operations(${q(action)},${q(kind)},${literal(id)},${literal(revision)},${json(values)},${q(randomUUID())})`;
  // The ungranted driver normally runs from the authenticated dispatcher.
  // This fixture retains the signed actor identity when invoking it directly.
  const call = (who, ...args) =>
    sql(`begin;set local request.jwt.claims=${q(JSON.stringify({ sub: who, role: "authenticated", aal: "aal2" }))};
      ${callSql(...args)};commit;`).then(JSON.parse);
  const read = (who, kind, id) => call(who, "read", kind, id);
  const update = (who, kind, current, values) =>
    call(who, "update", kind, current.id, current.revision, values);
  const create = (who, kind, values) =>
    call(who, "create", kind, null, null, values);
  const archive = (who, kind, current) =>
    call(who, "archive", kind, current.id, current.revision);
  const native = (who, statement) => actor(who, `select ${statement}`, "aal2");

  await assert.rejects(
    create(lecturer, "training_venue", {
      organisation_id: company,
      details: location,
    }),
    /42501/,
  );
  const venue = await create(management, "training_venue", {
    organisation_id: company,
    details: location,
    is_default: true,
  });
  assert.equal(venue.values.is_default, true);
  assert.match(venue.revision, /^[0-9a-f]{64}$/);
  await assert.rejects(
    actor(admin, callSql("read", "training_venue", venue.id), "aal2"),
    /42501/,
  );
  await assert.rejects(read(lecturer, "training_venue", venue.id), /42501/);
  await native(
    management,
    `public.save_training_venue(${q(company)},${q(venue.id)},1,${json({
      details: {
        ...location,
        access: entryCode,
        contact_email: "private@example.invalid",
      },
      is_default: true,
      archived: false,
    })})`,
  );
  await assert.rejects(
    update(management, "training_venue", venue, {
      details: { city: "Bremen" },
    }),
    /PT409/,
  );
  const protectedVenue = await read(management, "training_venue", venue.id);
  assert.deepEqual(protectedVenue.values.details, location);
  await assert.rejects(
    update(management, "training_venue", protectedVenue, {
      organisation_id: foreign,
    }),
    /22023/,
  );
  await assert.rejects(
    update(management, "training_venue", protectedVenue, {
      details: { access: "Skip normal editor" },
    }),
    /22023/,
  );
  const moved = await update(management, "training_venue", protectedVenue, {
    details: { room: "A24" },
  });
  assert.equal(moved.values.details.room, "A24");
  assert.equal(
    await sql(
      `select details->>'access' from private.training_venues where id=${q(venue.id)}`,
    ),
    entryCode,
  );
  const archived = await archive(management, "training_venue", moved);
  assert.equal(archived.values.archived, true);
  assert.equal(archived.values.is_default, false);
  assert.equal(
    (await update(management, "training_venue", archived, { archived: false }))
      .values.archived,
    false,
  );

  const deliveryDefaults = {
    mode: "hybrid",
    venue_id: venue.id,
    meeting_platform: "teams",
    meeting_url: meeting,
    meeting_access: meetingAccess,
    teaching_instructions: presetNotes,
  };
  await native(
    management,
    `public.save_training_delivery(${q(run)},0,${json({
      defaults: deliveryDefaults,
      overrides_enabled: true,
      overrides: { [later]: { mode: "online", meeting_access: meetingAccess } },
    })})`,
  );
  const delivery = await read(management, "training_delivery", run);
  assert.deepEqual(delivery.values.defaults, {
    mode: "hybrid",
    venue_id: venue.id,
    meeting_platform: "teams",
  });
  assert.deepEqual(delivery.values.overrides, { [later]: { mode: "online" } });
  assert.deepEqual(
    delivery.values.sessions.map(({ id }) => id),
    [today, later],
  );
  for (const hidden of [meetingAccess, presetNotes, meeting, entryCode]) {
    assert.equal(JSON.stringify(delivery).includes(hidden), false);
  }
  await assert.rejects(
    update(management, "training_delivery", delivery, {
      defaults: { meeting_url: meeting },
    }),
    /22023/,
  );
  await assert.rejects(
    update(management, "training_delivery", delivery, {
      overrides: { [randomUUID()]: { mode: "online" } },
    }),
    /42501/,
  );
  const portable = await update(management, "training_delivery", delivery, {
    defaults: { meeting_platform: "zoom" },
    overrides: { [later]: null },
  });
  assert.deepEqual(portable.values.overrides, {});
  assert.equal(portable.values.defaults.meeting_platform, "zoom");
  assert.equal(
    await sql(
      `select defaults->>'meeting_url' from private.training_course_delivery where course_run_id=${q(run)}`,
    ),
    meeting,
  );
  assert.equal(
    await sql(
      `select config->>'meeting_access' from private.training_session_delivery where course_session_id=${q(later)}`,
    ),
    meetingAccess,
  );

  const initialDispatch = await read(
    management,
    "company_dispatch_settings",
    company,
  );
  assert.deepEqual(initialDispatch.values, { contact_id: null });
  await assert.rejects(
    update(management, "company_dispatch_settings", initialDispatch, {
      contact_id: foreignContact,
    }),
    /42501/,
  );
  await assert.rejects(
    read(lecturer, "company_dispatch_settings", company),
    /42501/,
  );
  const selectedContact = await update(
    management,
    "company_dispatch_settings",
    initialDispatch,
    { contact_id: contact },
  );
  assert.deepEqual(selectedContact.values, { contact_id: contact });
  await native(
    management,
    `public.save_company_dispatch_settings(${q(company)},null,null)`,
  );
  await assert.rejects(
    update(management, "company_dispatch_settings", selectedContact, {
      contact_id: contact,
    }),
    /PT409/,
  );

  const workflow = await create(management, "work_template", {
    title: "Fictional course workflow",
    shared: true,
    items: [{ title: "Check materials", days: 2 }],
  });
  assert.equal(workflow.values.shared, true);
  await assert.rejects(read(admin, "work_template", workflow.id), /42501/);
  await assert.rejects(
    create(lecturer, "work_template", {
      title: "Shared without permission",
      shared: true,
      items: [{ title: "Check materials", days: 2 }],
    }),
    /42501/,
  );
  assert.equal(
    (await archive(management, "work_template", workflow)).values.archived,
    true,
  );

  const preset = await create(management, "training_operational_preset", {
    organisation_id: company,
    name: "Fictional JSON operations preset",
    config: {
      time_zone: "Europe/Berlin",
      starts_at: "09:00",
      ends_at: "15:00",
    },
  });
  const presetConfig = {
    ...preset.values.config,
    contact_id: contact,
    delivery: {
      mode: "hybrid",
      venue_id: venue.id,
      meeting_platform: null,
      teaching_instructions: presetNotes,
    },
  };
  await native(
    management,
    `public.save_training_operational_preset(${q(company)},${q(preset.id)},1,${json(
      {
        name: preset.values.name,
        config: presetConfig,
        archived: false,
      },
    )})`,
  );
  const scopedPreset = await read(
    management,
    "training_operational_preset",
    preset.id,
  );
  assert.equal(
    scopedPreset.values.config.delivery.teaching_instructions,
    undefined,
  );
  await assert.rejects(
    update(management, "training_operational_preset", scopedPreset, {
      config: { delivery: null },
    }),
    /22023/,
  );
  const revisedPreset = await update(
    management,
    "training_operational_preset",
    scopedPreset,
    { config: { delivery: { meeting_platform: "zoom" } } },
  );
  assert.equal(revisedPreset.values.config.delivery.meeting_platform, "zoom");
  assert.equal(
    await sql(
      `select config->'delivery'->>'teaching_instructions' from private.training_operational_presets where id=${q(preset.id)}`,
    ),
    presetNotes,
  );
  assert.equal(
    (await archive(management, "training_operational_preset", revisedPreset))
      .values.archived,
    true,
  );
  console.log(
    "Operations JSON validated native dispatch, locations, delivery, workflows and secret retention.",
  );
});
