/** Replay the real chat archive functions in one isolated PostgreSQL installation. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase(
  "chat_archive",
  async ({ sql, actor }) => {
    const [
      manager,
      lecturer,
      outsider,
      learner,
      companyReader,
      organisation,
      template,
      run,
      course,
    ] = Array.from({ length: 9 }, randomUUID);
    const people = [
      [manager, "admin", "Fictional Manager"],
      [lecturer, "lecturer", "Fictional Lecturer"],
      [outsider, "admin", "Fictional Outsider"],
      [learner, "participant", "Fictional Learner"],
      [companyReader, "client", "Fictional Company Contact"],
    ];
    await sql(`
      insert into auth.users(id,email,email_confirmed_at) values
        ${people.map(([id]) => `(${q(id)},${q(`${id}@example.invalid`)},now())`).join(",")};
      insert into public.user_roles(user_id,role) values
        ${people.map(([id, role]) => `(${q(id)},${q(role)})`).join(",")};
      ${people.map(([id, , name]) => `update public.profiles set display_name=${q(name)} where id=${q(id)};`).join("\n")}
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
      insert into public.chat_members(room_id,user_id) values (${q(course)},${q(manager)});
    `);
    const room = await actor(
      manager,
      `select public.create_chat_group('Fictional archive room',array[${q(lecturer)}]::uuid[])`,
    );
    const alternate = await actor(
      manager,
      `select public.create_dm(${q(lecturer)})`,
    );
    const json = (who, expression) =>
      actor(who, `select public.${expression}`).then(JSON.parse);
    const exportArchive = (who = manager, from = room) =>
      json(who, `export_chat_archive(${q(from)})`);
    const importArchive = (
      file,
      { who = manager, to = room, request = randomUUID(), apply = false } = {},
    ) =>
      json(
        who,
        `import_chat_archive(${q(to)},${q(JSON.stringify(file))},${q(request)},${apply})`,
      );
    const list = (who = manager, from = room) =>
      json(who, `list_chat_archives(${q(from)})`);
    const read = (id, { who = manager, from = room, before = null } = {}) =>
      json(who, `read_chat_archive(${q(from)},${q(id)},${before ?? "null"})`);
    const remove = (id, who = manager) =>
      json(who, `delete_chat_archive(${q(room)},${q(id)})`);
    const liveCount = () =>
      sql(`select count(*) from public.messages where room_id=${q(room)}`).then(
        Number,
      );
    const notices = () =>
      sql(
        `select count(*) from public.notifications where kind='chat_message'`,
      ).then(Number);

    const empty = await exportArchive();
    assert.deepEqual(empty.room, {
      id: room,
      kind: "topic",
      title: "Fictional archive room",
    });
    assert.deepEqual(empty.messages, []);
    assert.match(empty.proof, /^chat-hmac-v\d+:[0-9a-f]{64}$/);
    const emptyRequest = randomUUID();
    const emptyPreview = await importArchive(empty, { request: emptyRequest });
    assert.equal(emptyPreview.applied, false);
    assert.equal(emptyPreview.archive_id, null);
    assert.equal(emptyPreview.message_count, 0);
    await assert.rejects(importArchive(empty, { who: lecturer }), /PT409/);
    await assert.rejects(importArchive(empty, { to: alternate }), /PT409/);
    const unsigned = { ...empty };
    delete unsigned.proof;
    await assert.rejects(importArchive(unsigned, { apply: true }), /PT409/);
    await assert.rejects(
      importArchive(await json(manager, `export_chat_history(${q(room)})`)),
      /22023/,
    );
    const emptySaved = await importArchive(empty, {
      request: emptyRequest,
      apply: true,
    });
    assert.equal(emptySaved.applied, true);
    assert.equal(emptySaved.message_count, 0);
    assert.equal((await list()).items[0].id, emptySaved.archive_id);
    assert.deepEqual((await read(emptySaved.archive_id)).messages, []);
    assert.equal(
      (await importArchive(empty, { request: emptyRequest, apply: true }))
        .duplicate,
      true,
    );
    assert.equal(await liveCount(), 0);
    assert.deepEqual(await remove(emptySaved.archive_id), { deleted: true });
    console.log(
      "PASS authentic empty exports round-trip without creating live messages",
    );
    await assert.rejects(exportArchive(outsider), /42501/);
    await assert.rejects(exportArchive(companyReader, course), /42501/);
    assert.deepEqual((await exportArchive(manager, course)).messages, []);
    await actor(
      manager,
      `select public.set_course_chat_protection(${q(run)},false,true,0)`,
    );
    await assert.rejects(exportArchive(manager, course), /PT403/);

    const [parent, child, document, version] = Array.from(
      { length: 4 },
      randomUUID,
    );
    await sql(`
      insert into public.documents(id,owner_id,uploaded_by,room_id,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values (${q(document)},${q(lecturer)},${q(lecturer)},${q(room)},'room','chat','Fictional.pdf','application/pdf',32,'clean',gen_random_uuid());
      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
      values (${q(version)},${q(document)},${q(lecturer)},gen_random_uuid(),1,'fixture/private-path','Fictional.pdf','application/pdf',32,'clean',repeat('1',64));
      update public.documents set current_version_id=${q(version)} where id=${q(document)};
      insert into public.messages(id,room_id,sender_id,client_id,request_hash,body,created_at)
        values (${q(parent)},${q(room)},${q(lecturer)},gen_random_uuid(),'fixture','Original private body',now()-interval '2 hours');
      insert into public.messages(id,room_id,sender_id,client_id,request_hash,body,document_id,created_at,edited_at)
        values (${q(child)},${q(room)},${q(lecturer)},gen_random_uuid(),'fixture','Archived reply',${q(document)},now()-interval '1 hour',now());
      insert into private.chat_message_replies(message_id,reply_to_id) values (${q(child)},${q(parent)});
      insert into public.message_reactions(message_id,user_id,emoji) values
        (${q(child)},${q(lecturer)},'👍'),(${q(child)},${q(manager)},'👍');
      insert into public.messages(room_id,sender_id,client_id,request_hash,body,created_at)
        select ${q(room)},${q(lecturer)},gen_random_uuid(),'fixture','Message ' || n,now()-interval '30 minutes'+make_interval(secs=>n)
        from generate_series(1,500) n;
    `);
    const file = await exportArchive();
    assert.equal(file.format, "luminovia.chat.archive");
    assert.equal(file.version, 1);
    assert.equal(file.messages.length, 502);
    assert.equal(file.messages[0].id, parent);
    assert.deepEqual(file.messages[1].reactions, [{ emoji: "👍", count: 2 }]);
    assert.deepEqual(file.messages[1].attachment, {
      name: "Fictional.pdf",
      mime_type: "application/pdf",
      size_bytes: 32,
    });
    assert.equal(file.messages[1].reply_to_id, parent);
    assert.ok(
      Date.parse(file.messages[1].edited_at) >
        Date.parse(file.messages[1].created_at),
    );
    assert.ok(!JSON.stringify(file).includes("fixture/private-path"));
    assert.ok(!JSON.stringify(file).includes(version));
    const baselineNotices = await notices();
    const request = randomUUID();
    const preview = await importArchive(file, { request });
    assert.equal(preview.applied, false);
    assert.equal(preview.archive_id, null);
    assert.equal(preview.message_count, 502);
    assert.deepEqual(await list(), { items: [] });
    await assert.rejects(importArchive(file, { who: lecturer }), /PT409/);
    await assert.rejects(importArchive(file, { who: outsider }), /42501/);
    await assert.rejects(importArchive(file, { to: alternate }), /PT409/);
    const changed = structuredClone(file);
    changed.messages[0].body = "Fabricated original";
    await assert.rejects(importArchive(changed, { apply: true }), /PT409/);
    await assert.rejects(
      importArchive({ ...file, proof: `chat-hmac-v999999:${"a".repeat(64)}` }),
      /PT409/,
    );
    const stored = await Promise.all([
      importArchive(file, { request, apply: true }),
      importArchive(file, { request, apply: true }),
    ]);
    const archiveId = stored[0].archive_id;
    assert.equal(stored[1].archive_id, archiveId);
    assert.deepEqual(stored.map(({ duplicate }) => duplicate).sort(), [
      false,
      true,
    ]);
    assert.equal(
      (await importArchive(file, { apply: true })).archive_id,
      archiveId,
    );
    assert.equal(await liveCount(), 502);
    assert.equal(await notices(), baselineNotices);
    assert.equal((await list()).items[0].message_count, 502);
    assert.deepEqual(await list(lecturer), { items: [] });
    await assert.rejects(read(archiveId, { who: lecturer }), /42501/);
    await assert.rejects(read(archiveId, { from: alternate }), /42501/);
    assert.deepEqual(await remove(archiveId, lecturer), { deleted: false });
    assert.equal(
      await sql(`select count(*) from private.chat_archive_messages
      where archive_id=${q(archiveId)} and ciphertext like 'chat-v1:%'`),
      "502",
    );
    assert.equal(
      await sql(`select count(*) from public.audit_events where resource_id=${q(archiveId)}
      and action='chat.archive.imported' and details='{}'::jsonb`),
      "1",
    );

    const allPages = [];
    let before = null;
    do {
      const page = await read(archiveId, { before });
      assert.ok(page.messages.length <= 100);
      allPages.unshift(...page.messages);
      before = page.next_before_position;
    } while (before !== null);
    assert.deepEqual(
      allPages,
      file.messages.map((message, index) => ({
        ...message,
        position: index + 1,
      })),
    );
    await assert.rejects(read(archiveId, { before: 0 }), /22023/);
    console.log(
      "PASS full archive round-trip, authentic same-account sources, encryption, stable browsing and no live sends",
    );

    const legacy = await json(manager, `export_chat_history(${q(room)})`);
    assert.equal(legacy.messages.length, 500);
    assert.equal(legacy.has_older_messages, true);
    const older = await json(
      manager,
      `export_chat_history(${q(room)},${q(legacy.next_before_at)},${q(legacy.next_before_id)})`,
    );
    const legacyArchive = await importArchive(older, { apply: true });
    assert.equal(legacyArchive.source, "legacy");
    assert.equal(legacyArchive.message_count, 2);
    const fabricatedLegacy = structuredClone(older);
    fabricatedLegacy.messages[0].sender_name = "Different sender";
    await assert.rejects(importArchive(fabricatedLegacy), /PT409/);
    await assert.rejects(
      importArchive(older, { to: alternate }),
      /22023|PT409/,
    );
    const refreshedFile = await exportArchive();
    await assert.rejects(
      importArchive(refreshedFile, { request, apply: true }),
      /PT409/,
    );

    await sql(
      `update public.documents set deleted_at=clock_timestamp() where id=${q(document)}`,
    );
    assert.equal(
      (await read(archiveId, { before: 3 })).messages[1].attachment,
      null,
    );
    await actor(manager, `select public.hide_chat_message(${q(parent)})`);
    const withoutParent = await read(archiveId, { before: 3 });
    assert.deepEqual(
      withoutParent.messages.map(({ id }) => id),
      [child],
    );
    assert.equal(withoutParent.messages[0].reply_to_id, null);
    assert.equal(
      await sql(`select count(*) from private.chat_archive_messages
      where archive_id=${q(archiveId)} and message_id=${q(parent)}`),
      "0",
    );
    await actor(lecturer, `select public.delete_message(${q(child)})`);
    assert.equal((await read(archiveId, { before: 3 })).messages.length, 0);
    assert.equal(
      await sql(
        `select count(*) from private.chat_archive_messages where message_id=${q(child)}`,
      ),
      "0",
    );
    await sql(
      `update public.chat_members set removed_at=now() where room_id=${q(room)} and user_id=${q(manager)}`,
    );
    await assert.rejects(read(archiveId), /42501/);
    await assert.rejects(list(), /42501/);
    await sql(
      `update public.chat_members set removed_at=null where room_id=${q(room)} and user_id=${q(manager)}`,
    );
    assert.deepEqual(await remove(legacyArchive.archive_id), { deleted: true });
    assert.deepEqual(await remove(legacyArchive.archive_id), {
      deleted: false,
    });
    console.log(
      "PASS legacy proven rows, changed inputs, current entitlement, hidden/deleted text, and attachment retraction",
    );

    const [expired, recent] = Array.from({ length: 2 }, randomUUID);
    await sql(`
      insert into public.messages(id,room_id,sender_id,client_id,request_hash,body,created_at) values
        (${q(expired)},${q(alternate)},${q(lecturer)},gen_random_uuid(),'fixture','Expired archive body',now()-interval '12 hours'),
        (${q(recent)},${q(alternate)},${q(lecturer)},gen_random_uuid(),'fixture','Still visible',now()-interval '1 hour');
    `);
    const dmFile = await exportArchive(manager, alternate);
    const dmSaved = await importArchive(dmFile, { to: alternate, apply: true });
    await actor(manager, `select public.set_chat_retention_policy(null,8,0)`);
    assert.deepEqual(
      (await exportArchive(manager, alternate)).messages.map(({ id }) => id),
      [recent],
    );
    assert.deepEqual(
      (await read(dmSaved.archive_id, { from: alternate })).messages.map(
        ({ id }) => id,
      ),
      [recent],
    );
    await sql("select private.prune_chat_messages()");
    assert.equal(
      await sql(
        `select count(*) from private.chat_archive_messages where message_id=${q(expired)}`,
      ),
      "0",
    );
    for (const [kind, id] of [
      ["message", recent],
      ["chat_room", alternate],
      ["account", manager],
    ]) {
      assert.equal(
        await sql(
          `select private.deletion_selector(private.deletion_scope(${q(kind)},${q(id)}), 'private.chat_archive_messages') is not null`,
        ),
        "t",
      );
    }
    assert.equal(
      await sql(`select has_function_privilege('anon','public.export_chat_archive(uuid)','EXECUTE')
      or has_function_privilege('service_role','public.import_chat_archive(uuid,jsonb,uuid,boolean)','EXECUTE')
      or has_table_privilege('authenticated','private.chat_archive_messages','SELECT')`),
      "f",
    );
    const restGate = (path, method, profile = "public") =>
      actor(
        learner,
        `set local request.path=${q(`/rpc/${path}`)};
        set local request.method=${q(method)};
        set local request.headers=${q(JSON.stringify({ "accept-profile": profile }))};
        select public.require_portal_access();`,
      );
    await restGate("export_chat_history", "POST");
    await restGate("export_chat_archive", "GET");
    await restGate("import_chat_archive", "POST");
    await assert.rejects(restGate("import_chat_archive", "GET"), /42501/);
    await assert.rejects(
      restGate("read_chat_archive", "POST", "private"),
      /42501/,
    );
    await assert.rejects(exportArchive(learner, course), /42501/);
    await actor(
      manager,
      `select public.set_course_chat_protection(${q(run)},false,false,1)`,
    );
    const link = randomUUID();
    await sql(`
      insert into private.company_participant_link_requests
        (id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
        select ${q(link)},${q(organisation)},${q(manager)},gen_random_uuid(),
          luminovia_user_id,id,'accepted',clock_timestamp()+interval '1 day'
        from public.profiles where id=${q(learner)};
      insert into private.company_participant_memberships
        (organisation_id,user_id,status,link_request_id,invited_by,joined_at)
        values (${q(organisation)},${q(learner)},'active',${q(link)},${q(manager)},clock_timestamp());
      insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
        values (${q(run)},${q(learner)},'enrolled',${q(manager)});
      insert into public.chat_members(room_id,user_id) values (${q(course)},${q(learner)}) on conflict do nothing;
      insert into public.messages(room_id,sender_id,client_id,request_hash,body)
        values (${q(course)},${q(manager)},gen_random_uuid(),'fixture','Available to the enrolled learner');
    `);
    const learnerFile = await exportArchive(learner, course);
    const learnerArchive = await importArchive(learnerFile, {
      who: learner,
      to: course,
      apply: true,
    });
    assert.equal(
      (await read(learnerArchive.archive_id, { who: learner, from: course }))
        .messages.length,
      1,
    );
    await actor(
      manager,
      `select public.set_course_chat_protection(${q(run)},false,true,2)`,
    );
    await assert.rejects(
      read(learnerArchive.archive_id, { who: learner, from: course }),
      /PT403/,
    );
    console.log(
      "PASS effective expiry and native pruning cascade, reviewed deletion scope, and restrictive grants",
    );

    // Exactly five copies in the first room are allowed. Fetching one file
    // again must still be a successful idempotent retry at the quota boundary.
    let lastFile;
    for (let index = 0; index < 4; index += 1) {
      lastFile = await exportArchive();
      await importArchive(lastFile, { apply: true });
    }
    await assert.rejects(
      importArchive(await exportArchive(), { apply: true }),
      /PT429/,
    );
    assert.equal(
      (await importArchive(lastFile, { apply: true })).duplicate,
      true,
    );
    await assert.rejects(
      actor(
        manager,
        `select public.import_chat_archive(${q(room)},
      jsonb_build_object('format','luminovia.chat.archive','version',1,'exported_at',now(),
        'room',jsonb_build_object('kind','topic'),'messages',jsonb_build_array(jsonb_build_object('body',repeat('x',8388608)))),
      gen_random_uuid())`,
      ),
      /54000/,
    );
    await sql(`insert into public.messages(room_id,sender_id,client_id,request_hash,body)
      select ${q(room)},${q(lecturer)},gen_random_uuid(),'fixture','Bound fixture ' || n from generate_series(1,1501) n`);
    await assert.rejects(exportArchive(), /54000/);
    assert.equal(
      (await json(manager, `export_chat_history(${q(room)})`)).messages.length,
      500,
    );
    console.log(
      "PASS archive caps reject truncation, preserve legacy page export, and make retries safe at quota",
    );
  },
  { verbose: true },
);
