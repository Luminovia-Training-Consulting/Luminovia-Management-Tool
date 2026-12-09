/** Exercise own preferences and transactional announcement publication through a real plan. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase(
  "platform_json_preferences",
  async ({ sql, actor }) => {
    const [admin, manager, lecturer] = Array.from({ length: 3 }, randomUUID);
    const actors = [
      [admin, "admin"],
      [manager, "management"],
      [lecturer, "lecturer"],
    ];
    await sql(`
    insert into auth.users(id,email,email_confirmed_at) values
      ${actors.map(([id]) => `(${q(id)},${q(`${id}@example.invalid`)},now())`).join(",")};
    insert into public.user_roles(user_id,role) values
      ${actors.map(([id, role]) => `(${q(id)},${q(role)})`).join(",")};
    update public.profiles set phone='+49 30 555 0100' where id=${q(admin)};
  `);

    const plan = async (
      who,
      operations,
      apply = false,
      request = randomUUID(),
    ) => {
      const body = {
        format: "luminovia.platform.plan",
        version: 1,
        operations,
      };
      return JSON.parse(
        await actor(
          who,
          `select public.platform_json_plan(${q(JSON.stringify(body))},${q(request)},${apply})`,
        ),
      );
    };
    const one = async (who, op, apply = false, request) =>
      (await plan(who, [op], apply, request)).results[0];
    const read = (kind, id) => ({
      key: kind,
      kind,
      action: "read",
      ...(id ? { id } : {}),
    });
    const edit = (original, values) => ({
      key: original.key,
      kind: original.kind,
      action: "update",
      revision: original.revision,
      values,
      ...(original.id ? { id: original.id } : {}),
    });
    const native = async (who, expression) =>
      JSON.parse(await actor(who, `select public.${expression}`));

    const changes = {
      notification_preferences: { chat: false, events: false },
      contact_visibility: { email_visible: true },
      ui_preferences: { language: "en", theme: "dark" },
      calendar_colors: { personal_event_color: "#E1EDDA" },
      dashboard_preferences: { hidden_widgets: ["activity"] },
      attention_preferences: {
        enabled: true,
        start_time: "20:00",
        end_time: "06:00",
        time_zone: "Europe/Berlin",
      },
      profile_topic_preferences: { visible: false },
      delivery_preferences: {
        email_enabled: false,
        quiet_start: "21:00",
        quiet_end: "07:00",
      },
    };
    const reads = Object.keys(changes).map((kind) => read(kind));
    const original = (await plan(admin, reads)).results;
    const other = (await plan(manager, reads)).results;
    const byKind = (kind) => original.find((entry) => entry.kind === kind);
    const contact = byKind("contact_visibility");
    assert.deepEqual(contact.values, {
      email_visible: false,
      phone_visible: false,
    });
    assert.equal(contact.id, undefined);
    assert.equal(byKind("delivery_preferences").values.quiet_start, null);
    assert.ok(
      original.every(
        (entry, index) =>
          /^[0-9a-f]{64}$/.test(entry.revision) &&
          entry.revision !== other[index].revision,
      ),
    );
    await assert.rejects(one(lecturer, read("ui_preferences")), /42501/);
    await assert.rejects(
      one(manager, read("contact_visibility", admin)),
      /22023/,
    );
    await assert.rejects(
      one(manager, edit(contact, changes.contact_visibility), true),
      /PT409/,
    );
    await assert.rejects(
      one(
        admin,
        edit(contact, { email_address: "alternate@example.invalid" }),
        true,
      ),
      /22023/,
    );

    const operations = original.map((entry) =>
      edit(entry, changes[entry.kind]),
    );
    await assert.rejects(
      plan(
        admin,
        [
          operations[0],
          edit(byKind("calendar_colors"), { personal_event_color: "#050505" }),
        ],
        true,
      ),
      /22023/,
    );
    assert.deepEqual((await plan(admin, reads)).results, original);
    const rehearsal = await plan(admin, operations);
    assert.equal(rehearsal.applied, false);
    assert.equal(
      rehearsal.results.find((entry) => entry.kind === "contact_visibility")
        .values.email_visible,
      true,
    );
    assert.deepEqual((await plan(admin, reads)).results, original);

    const request = randomUUID();
    const saved = await plan(admin, operations, true, request);
    assert.deepEqual(await plan(admin, operations, true, request), saved);
    assert.ok(
      saved.results.every(
        (entry) => !entry.values && /^[0-9a-f]{64}$/.test(entry.revision),
      ),
    );
    const current = (await plan(admin, reads)).results;
    for (const entry of current) {
      const before = byKind(entry.kind);
      assert.deepEqual(entry.values, {
        ...before.values,
        ...changes[entry.kind],
      });
      assert.notEqual(entry.revision, before.revision);
    }
    assert.deepEqual((await plan(manager, reads)).results, other);
    await assert.rejects(one(admin, operations[0], true), /PT409/);
    assert.equal(
      (await native(admin, "notification_preferences()")).events,
      false,
    );
    assert.equal((await native(admin, "ui_preferences()")).theme, "dark");
    assert.equal(
      (await native(admin, "get_my_calendar_color_preferences()"))
        .personal_event_color,
      "#E1EDDA",
    );

    // A normal UI save invalidates the plan digest. Concurrent plan writes also
    // use the same profile lock, so stale revisions cannot overwrite each other.
    const reviewedUi = await one(admin, read("ui_preferences"));
    await native(admin, `save_ui_preferences(${q('{"theme":"light"}')})`);
    await assert.rejects(
      one(admin, edit(reviewedUi, { theme: "system" }), true),
      /PT409/,
    );
    const freshUi = await one(admin, read("ui_preferences"));
    const concurrent = await Promise.allSettled([
      one(admin, edit(freshUi, { theme: "dark" }), true),
      one(admin, edit(freshUi, { sidebar_collapsed: true }), true),
    ]);
    assert.equal(
      concurrent.filter(({ status }) => status === "fulfilled").length,
      1,
    );
    assert.match(
      concurrent.find(({ status }) => status === "rejected").reason.message,
      /PT409/,
    );
    console.log(
      "PASS own preference scope, partial updates, no raw contact details, native CAS and atomic rehearsal",
    );

    await sql(`
      update private.push_configuration set enabled=true;
      insert into private.push_subscriptions(user_id,endpoint,p256dh,auth_secret,device_token,label)
      values (${q(manager)},'https://fcm.googleapis.com/fixture/announcement','fixture','fixture',gen_random_uuid(),'Fictional device');
    `);
    const day = 86_400_000;
    const announcement = {
      title_de: "Fiktive Ankündigung",
      title_en: "Fictional announcement",
      body_de: "Fiktiver Hinweis",
      body_en: "Fictional notice",
      important: true,
      audience_roles: ["management"],
      time_zone: "Europe/Berlin",
      starts_at: new Date(Date.now() - day).toISOString(),
      ends_at: new Date(Date.now() + day).toISOString(),
    };
    const draft = await native(
      admin,
      `manage_announcement(null,'save',0,${q(randomUUID())},${q(JSON.stringify(announcement))})`,
    );
    const publication = read("announcement_publication", draft.id);
    const publish = edit(await one(admin, publication), {
      operation: "publish",
    });
    const sideEffects = () =>
      sql(`select jsonb_build_array(
    (select count(*) from private.announcement_publications where revision_id=${q(draft.draft.id)}),
    (select count(*) from public.notifications where kind='portal_announcement' and resource_id=${q(draft.draft.id)}),
    (select count(*) from private.notification_email_outbox queue join public.notifications notice on notice.id=queue.notification_id
      where notice.kind='portal_announcement' and notice.resource_id=${q(draft.draft.id)}),
    (select count(*) from private.notification_push_outbox queue join public.notifications notice on notice.id=queue.notification_id
      where notice.kind='portal_announcement' and notice.resource_id=${q(draft.draft.id)})
  )`).then(JSON.parse);
    await assert.rejects(
      one(
        admin,
        edit(await one(admin, publication), {
          operation: "publish",
          recipient: lecturer,
        }),
        true,
      ),
      /22023/,
    );
    assert.deepEqual(await sideEffects(), [0, 0, 0, 0]);
    const proposed = await one(admin, publish);
    assert.equal(proposed.values.has_publication, true);
    assert.equal((await one(admin, publication)).values.has_publication, false);
    assert.deepEqual(await sideEffects(), [0, 0, 0, 0]);

    const publicationRequest = randomUUID();
    const posted = await one(admin, publish, true, publicationRequest);
    assert.deepEqual(
      await one(admin, publish, true, publicationRequest),
      posted,
    );
    assert.deepEqual(await sideEffects(), [1, 1, 1, 1]);
    assert.equal(
      await sql(
        `select user_id from public.notifications where kind='portal_announcement' and resource_id=${q(draft.draft.id)}`,
      ),
      manager,
    );
    await assert.rejects(one(admin, publish, true), /PT409/);
    const currentPublication = await one(admin, publication);
    assert.equal(currentPublication.values.has_unpublished_changes, false);
    await one(admin, edit(currentPublication, { operation: "archive" }), true);
    assert.equal((await one(admin, publication)).values.archived, true);
    await assert.rejects(
      native(manager, `announcement(${q(draft.draft.id)})`),
      /42501/,
    );
    await one(
      admin,
      edit(await one(admin, publication), { operation: "recover" }),
      true,
    );
    assert.equal((await one(admin, publication)).values.archived, false);
    assert.deepEqual(await sideEffects(), [1, 1, 1, 1]);
    console.log(
      "PASS announcement rehearsal rolls back visibility and both outboxes; apply and archive use native lifecycle",
    );
  },
  { verbose: true },
);
