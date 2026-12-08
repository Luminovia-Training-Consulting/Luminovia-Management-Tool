/** Real isolated PostgreSQL support lifecycle, privacy, file and race checks. */
import assert from "node:assert/strict";
import {randomUUID} from "node:crypto";
import {quoteSql as q, withTestDatabase} from "./testing/database.mjs";
import {assertLmsResponse} from "./testing/premium-lms-contract.mjs";

await withTestDatabase("support_test", async ({sql, actor}) => {
    const owner = randomUUID(),
        peer = randomUUID(),
        admin = randomUUID(),
        support = randomUUID(),
        inactive = randomUUID();
    await sql(`insert into auth.users(id,email) values ${[owner, peer, admin, support, inactive].map((id) => `('${id}','${id}@example.invalid')`).join(",")};
    insert into public.user_roles values('${owner}','senior_lecturer'),('${peer}','senior_lecturer'),('${admin}','admin'),('${support}','lecturer');
    insert into public.role_permissions values('lecturer','support.manage');update public.profiles set active=false where id='${inactive}'`);
    const payload = {
        title: "Fictional support question %_",
        category: "technical",
        description: "Expected a readable fictional course page.",
    };
    const success = async (name, result, asJson = true) => {
        const value = await result;
        const body = asJson ? JSON.parse(value) : value;
        assertLmsResponse(name, body);
        return body;
    };
    const create = async (
        who,
        body = payload,
        key = randomUUID(),
        aal = "aal1",
    ) =>
        success("create_support_ticket", actor(
            who,
            `select public.create_support_ticket(${q(JSON.stringify(body))}::jsonb,'${key}')`,
            aal,
        ), false);
    const get = (who, id, aal = "aal1") =>
        success("support_ticket", actor(who, `select public.support_ticket('${id}')`, aal));
    const list = (who, search = "", aal = "aal1") =>
        success("support_tickets", actor(who, `select public.support_tickets(${q(search)})`, aal));
    const change = async (
        who,
        id,
        action,
        body,
        version,
        key = randomUUID(),
        aal = "aal1",
    ) =>
        success("update_support_ticket", actor(
            who,
            `select public.update_support_ticket('${id}',${q(action)},${q(JSON.stringify(body))}::jsonb,${version},'${key}')`,
            aal,
        ), false);
    let checks = 0;
    const check = async (name, fn) => {
        await fn();
        checks++;
        console.log(`PASS ${name}`);
    };
    let ticket;
    await check(
        "Create is actor-owned, literal search is scoped, and concurrent retries create exactly one ticket",
        async () => {
            const request = randomUUID();
            const results = await Promise.all([
                create(owner, payload, request),
                create(owner, payload, request),
            ]);
            assert.equal(results[0], results[1]);
            ticket = results[0];
            assert.equal(
                await sql(
                    `select count(*)
                     from private.support_tickets
                     where requester_id = '${owner}'`,
                ),
                "1",
            );
            assert.equal((await list(owner, "%_")).items[0].id, ticket);
            assert.equal((await list(peer)).items.length, 0);
            await assert.rejects(
                create(owner, {...payload, title: "Changed retry"}, request),
                /retry conflict/,
            );
        },
    );
    await check(
        "Peer/forged IDs and anonymous/inactive actors cannot access tickets or private ledgers",
        async () => {
            await assert.rejects(get(peer, ticket), /Support access denied/);
            await assert.rejects(get(peer, randomUUID()), /Support access denied/);
            await assert.rejects(get(inactive, ticket), /Support access denied/);
            await assert.rejects(
                sql("set role anon;select public.support_context()"),
                /permission denied/,
            );
            await assert.rejects(
                sql("set role authenticated;select public.support_context()"),
                /Support access denied/,
            );
            for (const who of [owner, admin, support])
                await assert.rejects(
                    actor(who, "select * from private.support_tickets", "aal1"),
                    /permission denied/,
                );
        },
    );
    await check(
        "Support requires its explicit capability and permission, with no commercial or private-message bypass",
        async () => {
            assert.equal((await get(support, ticket)).can_manage, true);
            assert.equal(
                await actor(
                    support,
                    "select private.has_permission('contracts.read') or private.has_permission('finance.manage')",
                    "aal1",
                ),
                "f",
            );
            const ownerContext = await success("support_context", actor(owner, "select public.support_context()"));
            assert.deepEqual(ownerContext.staff, []);
            assert.deepEqual(ownerContext.report, []);
            const managerContext = await success("support_context", actor(support, "select public.support_context()"));
            assert.ok(managerContext.staff.some(({id}) => id === support));
            assert.ok(managerContext.report.some(({category, total}) => category === "technical" && total === 1));
            assert.equal((await list(admin, "", "aal1")).items.length, 1);
        },
    );
    await check(
        "Malformed payloads, role-like fields and foreign resource references are rejected",
        async () => {
            for (const body of [
                {...payload, title: ""},
                {...payload, category: "sql"},
                {...payload, requester_id: peer},
                {...payload, title: []},
                {...payload, description: null},
            ])
                await assert.rejects(create(owner, body), /Invalid support ticket/);
            await assert.rejects(
                create(owner, {...payload, claim_id: randomUUID()}),
                /Related resource access denied/,
            );
            await assert.rejects(
                create(owner, {...payload, organisation_id: randomUUID()}),
                /Related resource access denied/,
            );
            await assert.rejects(
                actor(owner, "select public.support_tickets('', 'unknown')"),
                /Invalid support filter/,
            );
        },
    );
    await check(
        "Personal inbox remains self-only for managers and the staff inbox has independent access and grouped filters",
        async () => {
            const own = (who) => success("support_inbox", actor(who, "select public.support_inbox('own')"));
            const staff = (who, status) => success("support_inbox", actor(who, `select public.support_inbox('staff','',${q(status)})`));
            const staffTicket = await create(support, {...payload, title: "Fictional support staff requester"});
            assert.deepEqual((await own(support)).items.map(({id}) => id), [staffTicket]);
            assert.deepEqual((await own(owner)).items.map(({id}) => id), [ticket]);
            assert.deepEqual(new Set((await staff(support, "active")).items.map(({id}) => id)), new Set([staffTicket, ticket]));
            assert.deepEqual((await staff(support, "waiting_for_user")).items, []);
            assert.deepEqual((await staff(support, "finished")).items, []);
            await assert.rejects(staff(owner, ""), /Support access denied/);
            await assert.rejects(actor(inactive, "select public.support_inbox('own')"), /Support access denied/);
            await assert.rejects(sql("set role anon;select public.support_inbox('own')"), /permission denied/);
            await assert.rejects(actor(support, "select public.support_tickets('','active')"), /Invalid support filter/);
        },
    );
    await check(
        "Public ticket activity notifies the current assignee or falls back to the current support team",
        async () => {
            const nextAssignee = randomUUID();
            await sql(`insert into auth.users(id,email) values (${q(nextAssignee)},${q(`${nextAssignee}@example.invalid`)});
                insert into public.user_roles values (${q(nextAssignee)},'lecturer')`);
            const focused = await create(owner, {...payload, title: "Fictional support recipient handoff"});
            const clear = () => sql(`update public.notifications set read_at=clock_timestamp()
                where kind='support_update' and resource_id=${q(focused)}`);
            const unread = async () => JSON.parse(await sql(`select coalesce(jsonb_agg(user_id order by user_id),'[]')
                from public.notifications where kind='support_update' and resource_id=${q(focused)} and read_at is null`));
            const assign = (userId, version) => change(admin, focused, "assign", {user_id: userId}, version);

            await assign(support, 1);
            await clear();
            await assign(nextAssignee, 2);
            assert.equal((await get(admin, focused)).assigned_to, nextAssignee);
            assert.deepEqual(await unread(), [owner, nextAssignee].sort());

            await clear();
            await assign(null, 3);
            assert.equal((await get(admin, focused)).assigned_to, null);
            assert.deepEqual(await unread(), [owner, support, nextAssignee].sort());

            await assign(nextAssignee, 4);
            await clear();
            await sql(`delete from public.user_roles where user_id=${q(nextAssignee)}`);
            await assert.rejects(get(nextAssignee, focused), /Support access denied/);
            await change(owner, focused, "reply", {body: "Fictional public follow-up"}, 5);
            assert.equal((await get(admin, focused)).assigned_to, nextAssignee);
            assert.deepEqual(await unread(), [admin, support].sort());
            await clear();
            await change(admin, focused, "internal_note", {body: "Fictional private note"}, 6);
            assert.deepEqual(await unread(), []);
        },
    );
    await check(
        "Partial support links preserve hidden references and legacy updates retain full-replacement semantics",
        async () => {
            const editor = randomUUID(), organisation = randomUUID(),
                courseCompany = randomUUID(), template = randomUUID(), course = randomUUID();
            // The editor can access a course through their own company, but
            // support authority alone cannot reveal the separate linked company.
            await sql(`insert into auth.users(id,email) values (${q(editor)},${q(`${editor}@example.invalid`)});
                insert into public.user_roles values (${q(editor)},'lecturer'),(${q(editor)},'client');
                insert into public.organisations(id,name) values
                    (${q(organisation)},'Fictional private support company'),
                    (${q(courseCompany)},'Fictional support course company');
                insert into public.client_organisation_memberships(user_id,organisation_id)
                    values (${q(editor)},${q(courseCompany)});
                insert into public.course_templates(id,title) values (${q(template)},'Fictional support link course');
                insert into public.course_runs(id,template_id,organisation_id,published)
                    values (${q(course)},${q(template)},${q(courseCompany)},true)`);
            const linked = await create(admin, {
                ...payload,
                title: "Fictional partially editable links",
                organisation_id: organisation,
            });
            assert.equal((await get(editor, linked)).organisation_id, null);
            await assert.rejects(
                change(editor, linked, "links", {partial: true, organisation_id: null}, 1),
                /Related resource access denied/,
            );
            await assert.rejects(
                change(editor, linked, "links", {course_run_id: course}, 1),
                /Related resource access denied/,
            );
            await assert.rejects(
                change(editor, linked, "links", {partial: true, course_run_id: ""}, 1),
                /Invalid support links/,
            );
            const addition = {partial: true, course_run_id: course};
            const request = randomUUID();
            assert.equal(await change(editor, linked, "links", addition, 1, request), linked);
            assert.equal(await change(editor, linked, "links", addition, 1, request), linked);
            let current = await get(admin, linked);
            assert.equal(current.version, 2);
            assert.equal(current.course_run_id, course);
            assert.equal(current.organisation_id, organisation);
            await assert.rejects(
                change(editor, linked, "links", {partial: true, course_run_id: null}, 1),
                /Support ticket changed; reload/,
            );
            await change(editor, linked, "links", {partial: true, course_run_id: null}, 2);
            current = await get(admin, linked);
            assert.equal(current.version, 3);
            assert.equal(current.course_run_id, null);
            assert.equal(current.organisation_id, organisation);

            const legacy = await create(admin, {
                ...payload,
                title: "Fictional legacy support links",
                course_run_id: course,
                organisation_id: organisation,
            });
            await change(admin, legacy, "links", {course_run_id: ""}, 1);
            const replaced = await get(admin, legacy);
            assert.equal(replaced.course_run_id, null);
            assert.equal(replaced.organisation_id, null);
        },
    );
    await check(
        "Replies are append-only and retries do not duplicate messages, history or notifications",
        async () => {
            const key = randomUUID();
            await change(
                owner,
                ticket,
                "reply",
                {body: "A fictional update <script>safe text</script>"},
                1,
                key,
            );
            await change(
                owner,
                ticket,
                "reply",
                {body: "A fictional update <script>safe text</script>"},
                1,
                key,
            );
            assert.equal((await get(owner, ticket)).messages.length, 1);
            assert.equal((await get(owner, ticket)).version, 2);
            assert.equal(
                await sql(
                    `select count(*)
                     from private.support_events
                     where ticket_id = '${ticket}' and action ='reply'`,
                ),
                "1",
            );
            assert.equal(
                await sql(
                    `select count(*)
                     from public.notifications
                     where user_id = '${support}'
                       and resource_id = '${ticket}'`,
                ),
                "1",
            );
            await assert.rejects(
                change(owner, ticket, "reply", {body: "Different retry"}, 1, key),
                /retry conflict/,
            );
            await assert.rejects(
                actor(owner, "update private.support_messages set body='overwrite'"),
                /permission denied/,
            );
        },
    );
    await check(
        "Internal messages and internal history never appear in requester projections or notifications",
        async () => {
            const before = await sql(
                `select coalesce(max(created_at)::text, '')
                 from public.notifications
                 where user_id = '${owner}'
                   and resource_id = '${ticket}'`,
            );
            await change(
                support,
                ticket,
                "internal_note",
                {body: "Restricted fictional internal note"},
                2,
                randomUUID(),
                "aal1",
            );
            const own = await get(owner, ticket),
                staff = await get(support, ticket, "aal1");
            assert.equal(own.messages.length, 1);
            assert.equal(staff.messages.length, 2);
            assert.equal(JSON.stringify(own).includes("Restricted fictional"), false);
            assert.equal(
                own.events.some((e) => e.action === "internal_note"),
                false,
            );
            assert.equal(
                await sql(
                    `select coalesce(max(created_at)::text, '')
                     from public.notifications
                     where user_id = '${owner}'
                       and resource_id = '${ticket}'`,
                ),
                before,
            );
            await assert.rejects(
                change(
                    owner,
                    ticket,
                    "internal_note",
                    {body: "Attempted internal note"},
                    3,
                ),
                /Support management required/,
            );
        },
    );
    await check(
        "Versioned status transitions preserve reasons; requester cannot approve or silently close",
        async () => {
            await assert.rejects(
                change(
                    owner,
                    ticket,
                    "status",
                    {status: "in_progress", reason: "Start"},
                    3,
                ),
                /Support management required/,
            );
            await assert.rejects(
                change(
                    support,
                    ticket,
                    "status",
                    {status: "closed", reason: "Skip"},
                    3,
                    randomUUID(),
                    "aal1",
                ),
                /Invalid support status transition/,
            );
            await change(
                support,
                ticket,
                "status",
                {status: "in_progress", reason: "Investigating fictional problem"},
                3,
                randomUUID(),
                "aal1",
            );
            await change(
                support,
                ticket,
                "status",
                {status: "waiting_for_user", reason: "Need a reproduction"},
                4,
                randomUUID(),
                "aal1",
            );
            await change(
                owner,
                ticket,
                "reply",
                {body: "Reproduction supplied"},
                5,
            );
            await change(
                support,
                ticket,
                "status",
                {status: "resolved", reason: "Fictional fix verified"},
                6,
                randomUUID(),
                "aal1",
            );
            await assert.rejects(
                change(
                    owner,
                    ticket,
                    "reply",
                    {body: "Cannot reply while resolved"},
                    7,
                ),
                /Reopen ticket/,
            );
            await change(
                support,
                ticket,
                "status",
                {status: "closed", reason: "Resolution accepted"},
                7,
                randomUUID(),
                "aal1",
            );
            assert.equal((await get(owner, ticket)).status, "closed");
            await change(
                owner,
                ticket,
                "reopen",
                {reason: "A fictional regression remains"},
                8,
            );
            assert.equal((await get(owner, ticket)).status, "open");
            assert.equal(
                (await get(owner, ticket)).events.filter((e) => e.action === "status")
                    .length,
                4,
            );
        },
    );
    await check(
        "Two concurrent management changes cannot overwrite the same reviewed version",
        async () => {
            const outcomes = await Promise.allSettled([
                change(
                    support,
                    ticket,
                    "priority",
                    {priority: "high"},
                    9,
                    randomUUID(),
                    "aal1",
                ),
                change(
                    admin,
                    ticket,
                    "priority",
                    {priority: "urgent"},
                    9,
                    randomUUID(),
                    "aal1",
                ),
            ]);
            assert.equal(outcomes.filter((o) => o.status === "fulfilled").length, 1);
            assert.equal(
                outcomes.filter(
                    (o) =>
                        o.status === "rejected" &&
                        /PT409.*Support ticket changed/s.test(o.reason.message),
                ).length,
                1,
            );
            assert.equal((await get(owner, ticket)).version, 10);
        },
    );
    await check(
        "Assignments validate current active support capability and preserve ordinary user isolation",
        async () => {
            await assert.rejects(
                change(
                    support,
                    ticket,
                    "assign",
                    {user_id: peer},
                    10,
                    randomUUID(),
                    "aal1",
                ),
                /assignee unavailable/,
            );
            await change(
                support,
                ticket,
                "assign",
                {user_id: support},
                10,
                randomUUID(),
                "aal1",
            );
            assert.equal((await get(owner, ticket)).assigned_to, support);
            await assert.rejects(
                change(peer, ticket, "reply", {body: "Cross-user attempt"}, 11),
                /Support access denied/,
            );
        },
    );
    const makeFile = async (who, kind = "material", status = "clean") => {
        const document = randomUUID(),
            version = randomUUID();
        await sql(`insert into public.documents(id, owner_id, uploaded_by, scope, kind, original_name, mime_type, size_bytes, status, client_id)
                   values ('${document}', '${who}', '${who}', 'personal', ${q(kind)}, 'fictional.txt', 'text/plain', 10, ${q(status)}, '${randomUUID()}');
      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256) values('${version}','${document}','${who}','${randomUUID()}',1,'${randomUUID()}','fictional.txt','text/plain',10,${q(status)},repeat('a',64));update public.documents set current_version_id='${version}' where id='${document}'`);
        return {document, version};
    };
    let attachment, internalAttachment;
    await check(
        "Only dedicated own clean material uploads can be attached; contracts and foreign/quarantined files reject",
        async () => {
            for (const file of [
                await makeFile(owner, "contract"),
                await makeFile(peer),
                await makeFile(owner, "material", "quarantined"),
            ])
                await assert.rejects(
                    change(
                        owner,
                        ticket,
                        "attach",
                        {document_id: file.document, internal: false},
                        11,
                    ),
                    /Dedicated clean attachment required/,
                );
            attachment = await makeFile(owner);
            await change(
                owner,
                ticket,
                "attach",
                {document_id: attachment.document, internal: false},
                11,
            );
            assert.equal((await get(owner, ticket)).attachments.length, 1);
            assert.equal(
                await actor(
                    support,
                    `select private.can_access_document('${attachment.document}')`,
                    "aal1",
                ),
                "t",
            );
            assert.equal(
                await actor(
                    peer,
                    `select private.can_access_document('${attachment.document}')`,
                ),
                "f",
            );
            assert.equal(
                await actor(
                    support,
                    `select private.can_access_document('${attachment.document}')`,
                ),
                "t",
            );
            await assert.rejects(
                actor(
                    owner,
                    `select public.rename_document('${attachment.document}','hide.txt',true)`,
                ),
                /immutable/,
            );
            await assert.rejects(
                sql(
                    `update public.document_versions set sha256=repeat('b',64) where id='${attachment.version}'`,
                ),
                /immutable/,
            );
            const unrelated = await makeFile(peer);
            await assert.rejects(
                sql(
                    `update public.document_versions set document_id='${attachment.document}',version=2 where id='${unrelated.version}'`,
                ),
                /immutable/,
            );
        },
    );
    await check(
        "Restricted attachments remain hidden from requester and ordinary support tokens",
        async () => {
            const file = await makeFile(support);
            internalAttachment = file;
            await change(
                support,
                ticket,
                "attach",
                {document_id: file.document, internal: true},
                12,
                randomUUID(),
                "aal1",
            );
            assert.equal((await get(owner, ticket)).attachments.length, 1);
            assert.equal((await get(support, ticket, "aal1")).attachments.length, 2);
            assert.equal(
                await actor(
                    owner,
                    `select private.can_access_document('${file.document}')`,
                ),
                "f",
            );
            assert.equal(
                await actor(
                    admin,
                    `select private.can_access_document('${file.document}')`,
                    "aal1",
                ),
                "t",
            );
            assert.equal(
                await actor(
                    support,
                    `select private.can_access_document('${file.document}')`,
                ),
                "t",
                "Current support permission grants its explicitly attached evidence",
            );
        },
    );
    await check(
        "Current permission revocation and suspended owners remove ticket and attachment reads",
        async () => {
            await sql(
                `delete from public.role_permissions where role='lecturer' and permission='support.manage'`,
            );
            await assert.rejects(
                get(support, ticket, "aal1"),
                /Support access denied/,
            );
            assert.equal(
                await actor(
                    support,
                    `select private.can_access_document('${attachment.document}')`,
                    "aal1",
                ),
                "f",
            );
            assert.equal(
                await actor(
                    support,
                    `select private.can_access_document('${internalAttachment.document}')`,
                    "aal1",
                ),
                "f",
                "Former support uploader loses its own attached restricted evidence too",
            );
            await sql(`update public.profiles set active=false where id='${owner}'`);
            await assert.rejects(get(owner, ticket), /Support access denied/);
            assert.equal(
                await actor(
                    owner,
                    `select private.can_access_document('${attachment.document}')`,
                ),
                "f",
            );
        },
    );
    console.log(`\n${checks} support-desk PostgreSQL groups passed.`);
});
