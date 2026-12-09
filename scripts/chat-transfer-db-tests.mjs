/** Exercise chat export and posting reviewed drafts in an isolated PostgreSQL installation. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase(
  "chat_transfer",
  async ({ sql, actor }) => {
    const [
      admin,
      manager,
      lecturer,
      outsider,
      companyReader,
      organisation,
      template,
      run,
      course,
    ] = Array.from({ length: 9 }, randomUUID);
    const accounts = [
      [admin, "admin", "Fictional Admin"],
      [manager, "management", "Fictional Manager"],
      [lecturer, "lecturer", "Fictional Lecturer"],
      [outsider, "admin", "Other Fictional Admin"],
      [companyReader, "client", "Fictional Company Contact"],
    ];
    await sql(`
    insert into auth.users(id,email,email_confirmed_at) values
      ${accounts.map(([id]) => `(${q(id)},${q(`${id}@example.invalid`)},now())`).join(",")};
    insert into public.user_roles(user_id,role) values
      ${accounts.map(([id, role]) => `(${q(id)},${q(role)})`).join(",")};
    ${accounts.map(([id, , name]) => `update public.profiles set display_name=${q(name)} where id=${q(id)};`).join("\n")}
    insert into public.organisations(id,name) values (${q(organisation)},'Fictional company');
    insert into public.client_organisation_memberships(user_id,organisation_id)
      values (${q(companyReader)},${q(organisation)});
    insert into public.course_templates(id,title) values (${q(template)},'Fictional course');
    insert into public.course_runs(id,template_id,organisation_id)
      values (${q(run)},${q(template)},${q(organisation)});
    insert into private.company_premium_settings(organisation_id,enabled,activation)
      values (${q(organisation)},true,true) on conflict(organisation_id) do update set enabled=true,activation=true;
    insert into public.chat_rooms(id,kind,course_run_id,title)
      values (${q(course)},'participant_course',${q(run)},'Fictional course chat');
    insert into public.chat_members(room_id,user_id) values (${q(course)},${q(admin)});
  `);
    const topic = await actor(
      manager,
      `select public.create_chat_group('Fictional group',array[${q(lecturer)},${q(admin)}]::uuid[])`,
    );
    const direct = await actor(
      lecturer,
      `select public.create_dm(${q(admin)})`,
    );
    const read = (who, room = topic, before) =>
      actor(
        who,
        `select public.export_chat_history(${q(room)}${before ? `,${q(before.next_before_at)},${q(before.next_before_id)}` : ""})`,
      ).then(JSON.parse);
    const size = (room = topic) =>
      sql(`select count(*) from public.messages where room_id=${q(room)}`).then(
        Number,
      );
    const doc = (...bodies) => ({
      format: "luminovia.chat.message-drafts",
      version: 1,
      messages: bodies.map((body) => ({ body })),
    });
    const transfer = (
      who,
      payload,
      { apply = false, room = topic, request = randomUUID() } = {},
    ) =>
      actor(
        who,
        `select public.import_chat_message_drafts(${q(room)},${q(JSON.stringify(payload))},${q(request)},${apply})`,
      ).then(JSON.parse);
    const receipt = (applied, count) => ({
      format: "luminovia.chat.message-drafts.receipt",
      version: 1,
      applied,
      count,
    });

    const empty = await read(manager);
    assert.deepEqual(empty.room, { kind: "topic", title: "Fictional group" });
    assert.equal(empty.format, "luminovia.chat.history");
    assert.equal(empty.version, 1);
    assert.ok(Number.isFinite(Date.parse(empty.exported_at)));
    assert.deepEqual(empty.messages, []);
    assert.equal((await read(lecturer, direct)).room.title, "Fictional Admin");
    await assert.rejects(read(outsider, direct), /42501/);
    await assert.rejects(read(outsider), /42501/);
    await assert.rejects(read(companyReader, course), /42501/);
    assert.deepEqual((await read(admin, course)).messages, []);
    await actor(
      admin,
      `select public.set_course_chat_protection(${q(run)},false,true,0)`,
    );
    await assert.rejects(read(admin, course), /PT403/);
    await assert.rejects(
      transfer(admin, doc("Protected import"), { room: course, apply: true }),
      /PT403/,
    );
    await actor(
      admin,
      `select public.set_course_chat_protection(${q(run)},false,false,1)`,
    );
    await sql(
      `insert into public.chat_members(room_id,user_id) values (${q(course)},${q(companyReader)})`,
    );
    assert.deepEqual(
      await transfer(companyReader, doc("Own course draft"), {
        room: course,
        apply: true,
      }),
      receipt(true, 1),
    );
    assert.equal(
      (await read(companyReader, course)).messages[0].sender_name,
      "Fictional Company Contact",
    );
    await sql(
      `update public.client_organisation_memberships set removed_at=now() where user_id=${q(companyReader)}`,
    );
    await assert.rejects(read(companyReader, course), /42501/);
    await assert.rejects(
      transfer(companyReader, doc("Old entitlement"), {
        room: course,
        apply: true,
      }),
      /42501/,
    );

    const [hidden, deleted, old, current] = Array.from(
      { length: 4 },
      randomUUID,
    );
    await actor(admin, "select public.set_chat_retention_policy(null,8,0)");
    await sql(`
    insert into public.messages(id,room_id,sender_id,client_id,request_hash,body,created_at,edited_at,deleted_at) values
      (${q(hidden)},${q(topic)},${q(lecturer)},gen_random_uuid(),'fixture','Visible to others',now()-interval '2 hours',null,null),
      (${q(deleted)},${q(topic)},${q(lecturer)},gen_random_uuid(),'fixture','Retained revision content',now()-interval '2 hours',null,now()),
      (${q(old)},${q(topic)},${q(lecturer)},gen_random_uuid(),'fixture','Expired before cleanup',now()-interval '10 hours',null,null),
      (${q(current)},${q(topic)},${q(lecturer)},gen_random_uuid(),'fixture','Visible text',now()-interval '1 hour',now(),null);
  `);
    await actor(manager, `select public.hide_chat_message(${q(hidden)})`);
    const scoped = await read(manager);
    assert.deepEqual(
      scoped.messages.map(({ body }) => body),
      ["Visible text"],
    );
    assert.deepEqual(Object.keys(scoped.messages[0]).sort(), [
      "body",
      "created_at",
      "edited_at",
      "sender_name",
    ]);
    assert.equal(scoped.messages[0].sender_name, "Fictional Lecturer");
    assert.ok(
      Date.parse(scoped.messages[0].edited_at) >
        Date.parse(scoped.messages[0].created_at),
    );
    assert.deepEqual(
      (await read(admin)).messages.map(({ body }) => body),
      ["Visible to others", "Visible text"],
    );
    assert.equal(
      await size(),
      4,
      "expiry should take effect in downloads before physical pruning",
    );
    await actor(
      manager,
      `select public.set_chat_retention_policy(${q(topic)},0,0)`,
    );
    assert.equal(
      (await read(manager)).messages[0].body,
      "Expired before cleanup",
    );
    await actor(manager, `select public.clear_personal_chat(${q(topic)})`);
    assert.equal((await read(manager)).messages.length, 0);
    assert.equal((await read(admin)).messages.length, 3);
    console.log(
      "PASS chat export uses membership, effective retention, individual visibility and course transfer protection",
    );

    const optimistic = doc("The first draft", "Second draft\nTwo lines");
    const request = randomUUID();
    assert.deepEqual(
      await transfer(manager, optimistic, { request }),
      receipt(false, 2),
    );
    assert.equal(await size(), 4);
    for (const invalid of [
      empty,
      doc(),
      doc("\n\t "),
      doc(...Array(6).fill("Text")),
      { ...doc("Message"), recipient: lecturer },
      { ...doc("Message"), messages: [{ body: "Text", sender_id: lecturer }] },
      {
        ...doc("Message"),
        messages: [{ body: "Text", created_at: "2021-01-01" }],
      },
    ]) {
      await assert.rejects(
        transfer(manager, invalid, { apply: true }),
        /22023/,
      );
    }
    await assert.rejects(
      transfer(lecturer, optimistic, { apply: true }),
      /42501/,
    );
    await assert.rejects(
      transfer(outsider, optimistic, { apply: true }),
      /42501/,
    );
    assert.equal(await size(), 4);
    const confirmations = await Promise.all([
      transfer(manager, optimistic, { apply: true, request }),
      transfer(manager, optimistic, { apply: true, request }),
    ]);
    assert.deepEqual(confirmations, [receipt(true, 2), receipt(true, 2)]);
    assert.equal(await size(), 6);
    assert.equal(
      await sql(
        `select private.deletion_selector(private.deletion_scope('chat_room',${q(topic)}),'private.chat_message_draft_imports') is not null`,
      ),
      "t",
    );
    assert.deepEqual(
      (await read(manager)).messages.map(({ body, sender_name }) => [
        body,
        sender_name,
      ]),
      [
        ["The first draft", "Fictional Manager"],
        ["Second draft\nTwo lines", "Fictional Manager"],
      ],
    );
    await assert.rejects(
      transfer(manager, doc("Edited retry"), { apply: true, request }),
      /PT409/,
    );
    await assert.rejects(
      transfer(manager, doc("Edited retry"), {
        apply: true,
        room: direct,
        request,
      }),
      /42501/,
    );
    assert.equal(
      await sql(
        `select count(*) from public.messages where sender_id=${q(manager)} and room_id=${q(topic)} and body like 'chat-v1:%'`,
      ),
      "2",
    );
    assert.equal(
      await sql(
        `select count(*) from public.notifications notice join public.messages message on message.id=notice.resource_id where message.room_id=${q(topic)} and message.sender_id=${q(manager)} and notice.kind='chat_message'`,
      ),
      "4",
    );

    // Fail the second native send at the ordinary rate limit. The earlier send,
    // its inbox notices and the import receipt must roll back together.
    await sql(`insert into public.messages(room_id,sender_id,client_id,request_hash,body)
    select ${q(topic)},${q(manager)},gen_random_uuid(),'fixture','Fictional rate fixture'
    from generate_series(1,27)`);
    assert.equal(await size(), 33);
    const cappedRequest = randomUUID();
    await assert.rejects(
      transfer(manager, doc("Rate test one", "Rate test two"), {
        apply: true,
        request: cappedRequest,
      }),
      /P0001/,
    );
    assert.equal(await size(), 33);
    assert.equal(
      await sql(
        `select count(*) from private.chat_message_draft_imports where request_id=${q(cappedRequest)}`,
      ),
      "0",
    );
    await sql(
      `update public.user_roles set role='lecturer' where user_id=${q(manager)} and role='management'`,
    );
    await assert.rejects(
      transfer(manager, optimistic, { apply: true, request }),
      /42501/,
    );
    await sql(
      `update public.chat_members set removed_at=now() where room_id=${q(topic)} and user_id=${q(manager)}`,
    );
    await assert.rejects(read(manager), /42501/);
    console.log(
      "PASS message draft preview sends nothing, active role and membership gate apply, and native sends retry atomically",
    );

    // Fixture rows take the ordinary encrypted-at-rest path while exercising
    // the cap and stable chronological order in a room older than one page.
    await sql(`insert into public.messages(room_id,sender_id,client_id,request_hash,body,created_at)
    select ${q(topic)},${q(lecturer)},gen_random_uuid(),'fixture','Number ' || position,
      now()-interval '1 day'+make_interval(secs=>position)
    from generate_series(1,501) position`);
    const bounded = await read(admin);
    assert.equal(bounded.has_older_messages, true);
    assert.equal(bounded.messages.length, 500);
    assert.ok(
      bounded.messages.every(
        (message, index) =>
          !index ||
          Date.parse(message.created_at) >=
            Date.parse(bounded.messages[index - 1].created_at),
      ),
    );
    assert.ok(!bounded.messages.some(({ body }) => body === "Number 1"));
    const older = await read(admin, topic, bounded);
    assert.equal(older.has_older_messages, false);
    assert.equal(older.next_before_at, null);
    assert.equal(older.next_before_id, null);
    assert.ok(older.messages.some(({ body }) => body === "Number 1"));
    assert.ok(
      Date.parse(older.messages.at(-1).created_at) <
        Date.parse(bounded.messages[0].created_at),
    );
    await assert.rejects(read(outsider, topic, bounded), /42501/);
    await assert.rejects(
      actor(
        admin,
        `select public.export_chat_history(${q(topic)},null,${q(bounded.next_before_id)})`,
      ),
      /22023/,
    );
    assert.equal(
      await sql(`select has_function_privilege('anon','public.export_chat_history(uuid,timestamptz,uuid)','EXECUTE')
    or has_function_privilege('service_role','public.import_chat_message_drafts(uuid,jsonb,uuid,boolean)','EXECUTE')
    or has_table_privilege('authenticated','private.chat_message_draft_imports','SELECT')`),
      "f",
    );
    console.log(
      "PASS chat history is capped at 500 visible entries, reports omitted history and grants only actor-scoped use",
    );
  },
  { verbose: true },
);
