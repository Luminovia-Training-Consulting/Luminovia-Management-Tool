/** Test the private settings adapter through existing native gates on isolated PostgreSQL. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("platform_json_settings", async ({ sql, actor }) => {
  const identities = [
    [randomUUID(), "admin"],
    [randomUUID(), "admin"],
    [randomUUID(), "management"],
    [randomUUID(), "client"],
  ];
  const [[admin], [outsideAdmin], [manager], [client]] = identities;
  const [room, job] = Array.from({ length: 2 }, randomUUID);
  await sql(`
    insert into auth.users(id,email,email_confirmed_at) values
      ${identities.map(([id]) => `(${q(id)},${q(id + "@example.invalid")},now())`).join(",")};
    insert into public.user_roles(user_id,role) values
      ${identities.map(([id, role]) => `(${q(id)},${q(role)})`).join(",")};
    insert into public.chat_rooms(id,kind,title,owner_id)
      values(${q(room)},'topic','Fictional retention room',${q(admin)});
    insert into public.chat_members(room_id,user_id) values(${q(room)},${q(admin)});
    insert into private.notification_preferences(user_id)
      values(${q(admin)}),(${q(manager)}) on conflict (user_id) do nothing;
    insert into public.jobs(id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)
      values (${q(job)},'Fictional reviewed publication','Fictional customer','online','draft',
        100,'EUR','fixed_total',100,'Terms');
    insert into public.job_sessions(job_id,starts_at,ends_at)
      values (${q(job)},'2064-05-01T10:00:00Z','2064-05-01T11:00:00Z');
  `);

  const parameter = (value) => (value === null ? "null" : q(value));
  const invoke = (
    action,
    kind,
    id = null,
    revision = null,
    values = {},
    request = randomUUID(),
  ) =>
    `select private.platform_json_settings(${q(action)},${q(kind)},${parameter(id)},${parameter(revision)},${q(JSON.stringify(values))}::jsonb,${q(request)})`;
  // The driver is deliberately ungranted. Invoke with the same SQL role as the
  // dispatcher while retaining the real signed actor for the native checks.
  const call = (who, ...args) =>
    sql(`begin;set local request.jwt.claims=${q(JSON.stringify({ sub: who, role: "authenticated", aal: "aal2" }))};
      ${invoke(...args)};commit;`).then(JSON.parse);
  const read = (who, kind, id = null) => call(who, "read", kind, id);
  const save = (who, kind, snapshot, values) =>
    call(who, "update", kind, snapshot.id ?? null, snapshot.revision, values);

  const visibility = await read(manager, "assignment_customer_visibility");
  assert.match(visibility.revision, /^[0-9a-f]{64}$/);
  assert.deepEqual(Object.keys(visibility).sort(), ["revision", "values"]);
  await assert.rejects(read(client, "assignment_customer_visibility"), /42501/);
  await assert.rejects(
    read(manager, "assignment_customer_visibility", job),
    /22023/,
  );
  await assert.rejects(
    actor(admin, invoke("read", "assignment_customer_visibility"), "aal2"),
    /42501/,
  );
  const revisedVisibility = await save(
    manager,
    "assignment_customer_visibility",
    visibility,
    { lead_hours: 72 },
  );
  assert.equal(revisedVisibility.values.lead_hours, 72);
  assert.equal(revisedVisibility.values.mode, visibility.values.mode);
  assert.notEqual(revisedVisibility.revision, visibility.revision);
  await assert.rejects(
    save(manager, "assignment_customer_visibility", visibility, {
      lead_hours: 96,
    }),
    /PT409/,
  );
  await assert.rejects(
    save(manager, "assignment_customer_visibility", revisedVisibility, {
      lead_hours: "72",
    }),
    /22023/,
  );
  await assert.rejects(
    call(manager, "read", "assignment_customer_visibility", null, null, {
      lead_hours: 96,
    }),
    /22023/,
  );
  const nativeVisibility = JSON.parse(
    await actor(
      manager,
      "select public.assignment_customer_settings()",
      "aal2",
    ),
  );
  await actor(
    manager,
    `select public.save_assignment_customer_settings('on_confirmation',72,${nativeVisibility.revision})`,
    "aal2",
  );
  await assert.rejects(
    save(manager, "assignment_customer_visibility", revisedVisibility, {
      lead_hours: 96,
    }),
    /PT409/,
  );

  await assert.rejects(read(manager, "chat_retention"), /42501/);
  await assert.rejects(read(outsideAdmin, "chat_retention", room), /42501/);
  const roomRetention = await read(admin, "chat_retention", room);
  assert.deepEqual(roomRetention.values, { hours: null });
  const retained = await save(admin, "chat_retention", roomRetention, {
    hours: 168,
  });
  assert.deepEqual(retained.values, { hours: 168 });
  const inherited = await save(admin, "chat_retention", retained, {
    hours: null,
  });
  assert.deepEqual(inherited.values, { hours: null });
  const installationRetention = await read(admin, "chat_retention");
  await assert.rejects(
    save(admin, "chat_retention", installationRetention, { hours: null }),
    /22023/,
  );
  const configuredRetention = await save(
    admin,
    "chat_retention",
    installationRetention,
    { hours: 336 },
  );
  assert.deepEqual(configuredRetention.values, { hours: 336 });

  await assert.rejects(read(manager, "lecturer_compensation_policy"), /42501/);
  const policy = await read(admin, "lecturer_compensation_policy");
  await assert.rejects(
    save(admin, "lecturer_compensation_policy", policy, {
      regular_lecturer_percent: 67,
      senior_lecturer_percent: 49,
    }),
    /22023/,
  );
  const shares = await save(admin, "lecturer_compensation_policy", policy, {
    regular_lecturer_percent: 58.5,
    senior_lecturer_percent: 71,
  });
  assert.deepEqual(shares.values, {
    regular_lecturer_percent: 58.5,
    senior_lecturer_percent: 71,
  });

  const notifications = await read(manager, "notification_channels");
  const adminNotifications = await read(admin, "notification_channels");
  assert.notEqual(adminNotifications.revision, notifications.revision);
  await assert.rejects(read(manager, "notification_channels", admin), /22023/);
  await assert.rejects(
    save(manager, "notification_channels", notifications, {
      channels: { smtp: { active: true } },
    }),
    /22023/,
  );
  const selected = await save(manager, "notification_channels", notifications, {
    channels: { email: { chat: false } },
  });
  assert.equal(selected.values.channels.email.chat, false);
  assert.equal(
    selected.values.channels.email.forum,
    notifications.values.channels.email.forum,
  );
  assert.deepEqual(
    selected.values.channels.push,
    notifications.values.channels.push,
  );
  assert.deepEqual(
    (await read(admin, "notification_channels")).values,
    adminNotifications.values,
  );

  await assert.rejects(read(manager, "course_chat_protection"), /42501/);
  const protection = await read(admin, "course_chat_protection");
  const updatedProtection = await save(
    admin,
    "course_chat_protection",
    protection,
    { enabled: !protection.values.enabled },
  );
  assert.notEqual(updatedProtection.revision, protection.revision);
  assert.equal(updatedProtection.values.enabled, !protection.values.enabled);

  const plan = await read(manager, "job_publication_window", job);
  assert.equal(plan.values.state, null);
  const operation = {
    operation: "schedule",
    audience: "marketplace",
    lecturer_ids: [],
  };
  await assert.rejects(
    save(manager, "job_publication_window", plan, operation),
    /22023/,
  );
  await assert.rejects(
    save(manager, "job_publication_window", plan, {
      ...operation,
      opens_at: "2064-04-15T12:00:00",
    }),
    /22023/,
  );
  const scheduled = await save(manager, "job_publication_window", plan, {
    ...operation,
    opens_at: "2064-04-15T12:00:00+02:00",
  });
  assert.equal(scheduled.values.state, "scheduled");
  assert.equal(
    new Date(scheduled.values.opens_at).toISOString(),
    "2064-04-15T10:00:00.000Z",
  );
  assert.equal(
    await sql(`select status from public.jobs where id=${q(job)}`),
    "draft",
  );
  assert.equal(
    await sql(
      `select count(*) from public.notifications where resource_id=${q(job)}`,
    ),
    "0",
  );
  assert.equal(
    (
      await save(manager, "job_publication_window", scheduled, {
        operation: "cancel",
      })
    ).values.state,
    "cancelled",
  );

  const topic = await call(manager, "create", "taxonomy_topic", null, null, {
    label_de: "Fiktiver JSON-Begriff",
    label_en: "Fictional JSON term",
    kind: "topic",
  });
  assert.equal(topic.values.archived, false);
  assert.deepEqual(topic.values.aliases, []);
  const described = await save(manager, "taxonomy_topic", topic, {
    description_en: "Fictional description",
  });
  assert.equal(described.values.description_en, "Fictional description");
  await assert.rejects(
    save(manager, "taxonomy_topic", described, {
      archived: true,
      description_en: "No mixed change",
    }),
    /22023/,
  );
  const archived = await save(manager, "taxonomy_topic", described, {
    archived: true,
  });
  assert.equal(archived.values.archived, true);
  assert.equal(
    (await save(manager, "taxonomy_topic", archived, { archived: false }))
      .values.archived,
    false,
  );

  const draft = await call(admin, "create", "announcement_draft", null, null, {
    title_de: "Fiktive Meldung",
    title_en: "Fictional announcement",
    body_de: "Dies ist ein fiktiver Entwurf.",
    body_en: "This is a fictional draft.",
    starts_at: "2020-05-01T10:00:00Z",
    ends_at: "2064-05-01T10:00:00Z",
  });
  assert.equal(draft.values.time_zone, "Europe/Berlin");
  assert.equal(draft.values.important, false);
  assert.deepEqual(draft.values.audience_roles, []);
  const hidden = await save(admin, "announcement_draft", draft, {
    archived: true,
  });
  const recovered = await save(admin, "announcement_draft", hidden, {
    archived: false,
  });
  assert.equal(recovered.values.archived, false);
  assert.equal(
    await sql("select count(*) from private.announcement_publications"),
    "0",
  );

  await actor(
    admin,
    `select public.manage_announcement(${q(draft.id)},'publish',3,${q(randomUUID())},'{}')`,
    "aal2",
  );
  const published = await read(admin, "announcement_draft", draft.id);
  const edited = await save(admin, "announcement_draft", published, {
    body_en: "A new draft with no publication.",
  });
  assert.equal(edited.values.body_en, "A new draft with no publication.");
  assert.equal(
    await sql("select count(*) from private.announcement_publications"),
    "1",
  );
  assert.equal(
    await sql(`select revision.body_en from private.portal_announcements notice
      join private.announcement_revisions revision on revision.id = notice.published_revision_id where notice.id = ${q(draft.id)}`),
    "This is a fictional draft.",
  );
  await assert.rejects(
    save(admin, "announcement_draft", edited, { archived: true }),
    /22023/,
  );
  assert.equal(
    await sql(
      "select count(*) from public.notifications where kind='portal_announcement'",
    ),
    "0",
  );
  console.log(
    "Settings scopes, exact revisions, audited native edits and draft-only automation verified.",
  );
});
