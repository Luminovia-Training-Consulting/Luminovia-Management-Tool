/** Chat permission and transaction tests on actual PostgreSQL, in a disposable DB.
 * Auth helpers are compatible stubs here; the separate chat-api-check uses real JWTs/realtime.
 */
import {randomUUID} from "node:crypto";
import assert from "node:assert/strict";
import {quoteSql as quote, testDatabase} from "./testing/database.mjs";

const {sql, actor, run: runInDatabase} = testDatabase("chat_test", {verbose: false});
/** Calls the public RPC as the test identity and returns its scalar database value. */
const value = (id, fn, args = [], aal) =>
    actor(
        id,
        `select public.${fn}(${args.map((x) => (x === null ? "null" : typeof x === "boolean" ? String(x) : quote(x))).join(",")})`,
        aal,
    );
const a = randomUUID(),
    b = randomUUID(),
    c = randomUUID(),
    admin = randomUUID(),
    participant = randomUUID(),
    outsider = randomUUID();
let checks = 0;
/** Counts and reports a case only after all of its assertions have completed successfully. */
const check = async (name, fn) => {
    await fn();
    checks++;
    console.log(`PASS ${name}`);
};
await runInDatabase(async () => {
    await sql(`insert into auth.users(id,email_confirmed_at) values ${[a, b, c, admin, participant, outsider].map((id) => `('${id}',now())`).join(",")};
 insert into public.user_roles(user_id,role) values('${a}','lecturer'),('${b}','lecturer'),('${c}','senior_lecturer'),('${admin}','admin'),('${participant}','participant'),('${outsider}','participant');
 update public.profiles set display_name=case id when '${a}' then 'Fictional Alpha' when '${b}' then 'Fictional Beta' else 'Fictional Other' end;`);
    const group = await actor(
        a,
        `select public.create_chat_group('Original',array['${b}'::uuid,'${c}'::uuid],'topic',null)`,
    );
    await check(
        "Only owner can transfer to a current active member; owner cannot leave",
        async () => {
            await assert.rejects(
                value(a, "leave_topic_group", [group]),
                /Transfer ownership/,
            );
            await assert.rejects(
                value(b, "transfer_topic_group_owner", [group, c]),
                /denied/,
            );
            await assert.rejects(
                value(admin, "transfer_topic_group_owner", [group, c]),
                /denied/,
            );
            await assert.rejects(
                value(a, "transfer_topic_group_owner", [group, outsider]),
                /active member/,
            );
            await sql(`update public.profiles set active=false where id='${b}'`);
            await assert.rejects(
                value(a, "transfer_topic_group_owner", [group, b]),
                /active member/,
            );
            await sql(`update public.profiles set active=true where id='${b}'`);
            await value(a, "transfer_topic_group_owner", [group, b]);
            assert.equal(
                await sql(`select owner_id from public.chat_rooms where id='${group}'`),
                b,
            );
            await assert.rejects(
                value(b, "leave_topic_group", [group]),
                /Transfer ownership/,
            );
        },
    );
    await check(
        "Previous owner can leave and loses room, messages and settings",
        async () => {
            await value(a, "leave_topic_group", [group]);
            assert.equal(
                await sql(
                    `select removed_at is not null from public.chat_members where room_id='${group}' and user_id='${a}'`,
                ),
                "t",
            );
            await assert.rejects(value(a, "chat_group_settings", [group]), /denied/);
            await assert.rejects(
                value(a, "chat_messages", [group, null, null, "", 40]),
                /denied/,
            );
            await assert.rejects(value(a, "leave_topic_group", [group]), /denied/);
        },
    );
    await check(
        "Concurrent target departure and transfer cannot leave a nonmember owner",
        async () => {
            const second = await actor(
                b,
                `select public.create_chat_group('Parallel',array['${c}'::uuid],'topic',null)`,
            );
            const outcomes = await Promise.allSettled([
                value(b, "transfer_topic_group_owner", [second, c]),
                value(c, "leave_topic_group", [second]),
            ]);
            assert.equal(outcomes.filter((x) => x.status === "fulfilled").length, 1);
            assert.equal(outcomes.filter((x) => x.status === "rejected").length, 1);
            assert.equal(
                await sql(
                    `select count(*) from public.chat_rooms r join public.chat_members m on m.room_id=r.id and m.user_id=r.owner_id and m.removed_at is null where r.id='${second}'`,
                ),
                "1",
            );
        },
    );
    await check(
        "Direct and general rooms reject voluntary departure or transfer",
        async () => {
            const dm = await value(b, "create_dm", [c]);
            await assert.rejects(value(b, "leave_topic_group", [dm]), /denied/);
            await assert.rejects(
                value(b, "transfer_topic_group_owner", [dm, c]),
                /denied/,
            );
            await assert.rejects(
                sql(`set role anon;select public.leave_topic_group('${group}')`),
                /permission denied/,
            );
        },
    );
    console.log(`${checks} group ownership SQL checks passed`);
});
