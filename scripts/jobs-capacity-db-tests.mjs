/** Real PostgreSQL slot/currency/budget/concurrency checks. */
import {rpcResponse} from "./testing/openapi-contract.mjs";
import { takeoverLecturerFixtures } from "./testing/takeover-fixtures.mjs";
import assert from "node:assert/strict";
import {randomUUID} from "node:crypto";
import {quoteSql, withTestDatabase} from "./testing/database.mjs";

let checks = 0;
await withTestDatabase("job_capacity", async ({sql, actor}) => {
    const manager = randomUUID(),
        client = randomUUID(),
        teachers = Array.from({length: 12}, () => randomUUID());
    await sql(
        `insert into auth.users(id, email)
         values ('${manager}', 'capacity-admin@example.invalid'),
                ('${client}', 'capacity-client@example.invalid'), ${teachers.map((id, i) => `('${id}','capacity-${i}@example.invalid')`).join(",")};
        insert into public.user_roles(user_id, role)
        values ('${manager}', 'admin'),
               ('${client}', 'client'), ${teachers.map((id) => `('${id}','lecturer')`).join(",")}`,
    );
    await takeoverLecturerFixtures(sql, teachers);
    await actor(
        manager,
        "select public.configure_compensation_policy(31,73,0)",
        "aal1",
    );
    let day = 0;
    /** Creates a controlled job with an explicit currency and gross/net pricing variant. */
    const body = (gross = false, currency = "EUR") => {
        day += 3;
        return {
            title: "Fictional per-position teaching offer",
            description: "One entire multi-day block per lecturer position",
            customer_name: "Fictional position academy",
            delivery_type: "online",
            time_zone: "Europe/Berlin",
            status: "published",
            currency,
            rate_unit: "fixed_total",
            terms: "Immutable fictional position agreement",
            requires_contract: false,
            ...(gross
                ? {gross_amount: 100.01, gross_total_amount: 100.01}
                : {amount: 50, total_amount: 50}),
            sessions: [0, 1].map((n) => ({
                starts_at: new Date(Date.UTC(2042, 0, day + n, 8)).toISOString(),
                ends_at: new Date(Date.UTC(2042, 0, day + n, 9)).toISOString(),
            })),
        };
    };
    const jobResponse = rpcResponse("create_capacity_job");
    const boardResponse = rpcResponse("job_board");
    /** Creates the complete single-lecturer offer through create_capacity_job with controlled capacity, pricing and retry identity. */
    const create = async (
        capacity = 1,
        gross = false,
        key = randomUUID(),
        payload = body(gross),
    ) =>
        jobResponse(JSON.stringify(await actor(
            manager,
            `select public.create_capacity_job(${quoteSql(JSON.stringify(payload))}::jsonb,${capacity},'${key}')`,
            "aal1",
        )));
    /** Reads the current versioned management projection at the specified permission level. */
    const meta = async (job, who = manager, aal = "aal1") =>
        JSON.parse(await actor(who, `select public.job_lifecycle('${job}')`, aal));
    /** Calls the actual claim RPC; only the database result confirms whole-block allocation. */
    const claim = async (job, who, key = randomUUID()) => {
        const version = await sql(
            `select case when exists(select 1 from private.job_commission_offers where job_id = '${job}' and pricing_mode = 'role_split') then private.role_quote_version(terms_version, '${who}') else terms_version end
             from public.jobs
             where id = '${job}'`,
        );
        return JSON.parse(
            await actor(who, `select public.claim_job('${job}','${key}',${version})`),
        );
    };
    /** Cancels an accepted position through the business contract rather than directly editing claim rows. */
    const cancel = async (claimId, who) =>
        actor(
            who,
            `select public.cancel_job_assignment('${claimId}','Fictional position cancellation','${randomUUID()}')`,
        );
    /** Counts and reports a case only after all of its assertions have completed successfully. */
    const check = async (name, run) => {
        await run();
        checks++;
        console.log("PASS " + name);
    };
    await check(
        "Single-lecturer creation is atomic/idempotent and rejects invalid capacity or missing permission",
        async () => {
            for (const capacity of [0, 2, 21])
                await assert.rejects(create(capacity), /22023/);
            await assert.rejects(
                actor(
                    teachers[0],
                    `select public.create_capacity_job('${JSON.stringify(body())}'::jsonb,1,'${randomUUID()}')`,
                ),
                /42501/,
            );
            const payload = body(),
                key = randomUUID(),
                job = await create(1, false, key, payload);
            assert.equal(await create(1, false, key, payload), job);
            await assert.rejects(
                create(2, false, key, payload),
                /22023/,
            );
            const state = await meta(job);
            assert.equal(state.capacity, 1);
            assert.equal(state.confirmed_count, 0);
            assert.equal(state.open_positions, 1);
        },
    );
    await check(
        "Job creation and legacy totals retain single-position meaning",
        async () => {
            const payload = body(),
                job = await actor(
                    manager,
                    `select public.create_job(${quoteSql(JSON.stringify(payload))}::jsonb)`,
                    "aal1",
                );
            assert.equal((await meta(job)).capacity, 1);
            assert.equal((await meta(job)).capacity_basis, "single_position");
            await assert.rejects(
                sql(`update public.jobs
                     set capacity=3
                     where id = '${job}'`),
                /22023/,
            );
        },
    );
    await check(
        "Fifty concurrent claims confirm one lecturer for every session",
        async () => {
            const job = await create();
            const results = await Promise.all(
                Array.from({length: 50}, (_, i) =>
                    claim(job, teachers[i % teachers.length]),
                ),
            );
            assert.equal(results.filter((r) => r.status === "confirmed").length, 1);
            assert.ok(
                results.every((r) =>
                    ["confirmed", "filled", "already_assigned"].includes(r.status),
                ),
            );
            assert.equal(
                await sql(
                    `select count(distinct lecturer_id)
                     from public.job_claims
                     where job_id = '${job}'
                       and status = 'confirmed'`,
                ),
                "1",
            );
            assert.equal(
                await sql(
                    `select count(*)
                     from public.assignment_sessions a
                              join public.job_claims c on c.id = a.claim_id
                     where c.job_id = '${job}'
                       and a.released_at is null`,
                ),
                "2",
            );
            assert.equal(
                await sql(`select status
                           from public.jobs
                           where id = '${job}'`),
                "filled",
            );
            assert.equal((await meta(job)).open_positions, 0);
        },
    );
    await check(
        "An overlapping interval prevents the full claim",
        async () => {
            const job = await create();
            const [startsAt, endsAt] = JSON.parse(
                await sql(`select json_build_array(starts_at, ends_at)::text
                           from public.job_sessions
                           where job_id = '${job}'
                           order by starts_at limit 1`),
            );
            const eventId = await actor(
                teachers[1],
                `insert into public.personal_events(user_id, title, starts_at, ends_at, time_zone)
                 values ('${teachers[1]}', 'Fictional position conflict',
                         ${quoteSql(startsAt)}::timestamptz, ${quoteSql(endsAt)}::timestamptz, 'UTC')
                 returning id`,
            );
            assert.match(eventId, /^[0-9a-f-]{36}$/i);
            assert.equal(
                await sql(`select count(*) from public.personal_events
                           where id = '${eventId}' and user_id = '${teachers[1]}'`),
                "1",
                "The lecturer's private conflict event must be persisted before claiming",
            );
            assert.equal((await claim(job, teachers[1])).status, "conflict");
            assert.equal((await meta(job)).confirmed_count, 0);
            const key = randomUUID();
            const winner = await claim(job, teachers[0], key);
            assert.equal(winner.status, "confirmed");
            assert.deepEqual(await claim(job, teachers[0], key), winner);
            assert.equal((await claim(job, teachers[2])).status, "filled");
        },
    );
    await check(
        "Capacity remains one and accepted monetary quotes are preserved",
        async () => {
            const job = await create();
            const initial = await meta(job);
            assert.equal(initial.can_set_capacity, false);
            assert.equal(await sql(`select to_regprocedure('public.set_job_capacity(uuid,integer,integer,uuid)') is null`), "t");
            const c = await claim(job, teachers[2]);
            assert.equal(c.status, "confirmed");
            assert.equal((await meta(job)).capacity, 1);
            assert.equal(
                await sql(
                    `select total_amount
                     from public.job_claims
                     where id = '${c.claim_id}'`,
                ),
                "50.00",
            );
        },
    );
    await check(
        "The company budget stays exact, with successful release and full reassignment",
        async () => {
            const job = await create(1, true);
            const org = await sql(
                `select organisation_id
                 from private.job_commission_offers
                 where job_id = '${job}'`,
            );
            await actor(
                manager,
                `select public.manage_client_organisation('${client}','${org}')`,
                "aal1",
            );
            const confirmed = await claim(job, teachers[0]);
            assert.equal(confirmed.status, "confirmed");
            assert.equal(Number((await meta(job)).gross_budget), 100.01);
            assert.equal((await meta(job, teachers[0], "aal1")).gross_budget, null);
            /** Captures actual retained state before and after a concurrent or rejected action. */
            const summary = async () =>
                JSON.parse(
                    await actor(
                        client,
                        `select to_jsonb(s)
                         from public.client_spend_summary() s
                         where organisation_id = '${org}'`,
                    ),
                );
            let total = await summary();
            assert.equal(Number(total.request_count), 1);
            assert.equal(Number(total.assigned_count), 1);
            assert.equal(Number(total.gross_total_amount), 100.01);
            assert.equal(Number(total.gross_assigned_amount), 100.01);
            assert.equal(total.teachers.length, 1);
            let requests = JSON.parse(
                await actor(
                    client,
                    `select jsonb_agg(to_jsonb(r))
                     from public.client_requests('${org}') r`,
                ),
            );
            assert.equal(requests.length, 1);
            assert.equal(requests[0].assigned_lecturers.length, 1);
            assert.equal(Number(requests[0].gross_total_amount), 100.01);
            const snapshot = await sql(
                `select to_jsonb(l)
                 from private.claim_revenue_ledger l
                 where claim_id = '${confirmed.claim_id}'`,
            );
            await cancel(confirmed.claim_id, teachers[0]);
            assert.equal(
                await sql(
                    `select to_jsonb(l)
                     from private.claim_revenue_ledger l
                     where claim_id = '${confirmed.claim_id}'`,
                ),
                snapshot,
            );
            assert.equal((await meta(job)).confirmed_count, 0);
            // A future release with eligible lecturers reopens immediately.
            assert.equal((await meta(job)).open_positions, 1);
            assert.equal(await sql(`select status from public.jobs where id='${job}'`), "published");
            assert.equal(
                await sql(`select count(*) from public.audit_events where action='job.reopened_after_assignment_release' and resource_id='${job}'`),
                "1",
            );
            total = await summary();
            assert.equal(Number(total.gross_assigned_amount), 0);
            assert.equal(Number(total.request_count), 1);
            assert.equal((await claim(job, teachers[4])).status, "confirmed");
            assert.equal((await meta(job)).confirmed_count, 1);
            total = await summary();
            assert.equal(Number(total.gross_assigned_amount), 100.01);
            assert.equal(total.teachers.length, 1);
            assert.ok(!total.teachers.some((t) => t.id === teachers[0]));
            requests = JSON.parse(
                await actor(
                    client,
                    `select jsonb_agg(to_jsonb(r))
                     from public.client_requests('${org}') r`,
                ),
            );
            assert.equal(requests.length, 1);
            assert.equal(requests[0].assigned_lecturers.length, 1);
        },
    );
    await check(
        "Explicit management owners and future lecturer ownership stay usable",
        async () => {
            const managed = await create(),
                first = await claim(managed, teachers[3]);
            const managedRoom = await sql(
                `select id
                 from public.chat_rooms
                 where job_id = '${managed}'
                   and kind = 'lecturer_course'`,
            );
            await actor(
                teachers[3],
                `select public.manage_chat_member('${managedRoom}','${manager}',false)`,
            );
            // Fixture represents an explicitly assigned manager owner, whose authority
            // must survive another lecturer's cancellation without an admin bypass.
            await sql(
                `update public.chat_rooms
                 set owner_id='${manager}'
                 where id = '${managedRoom}'`,
            );
            await cancel(first.claim_id, teachers[3]);
            assert.equal(
                await sql(
                    `select owner_id
                     from public.chat_rooms
                     where id = '${managedRoom}'`,
                ),
                manager,
            );
            await actor(
                manager,
                `select public.manage_chat_member('${managedRoom}','${teachers[8]}',false)`,
                "aal1",
            );
            const lastJob = await create(),
                last = await claim(lastJob, teachers[5]);
            const lastRoom = await sql(
                `select id
                 from public.chat_rooms
                 where job_id = '${lastJob}'
                   and kind = 'lecturer_course'`,
            );
            await cancel(last.claim_id, teachers[5]);
            assert.equal(
                await sql(
                    `select owner_id is null
                     from public.chat_rooms
                     where id = '${lastRoom}'`,
                ),
                "t",
            );
            assert.equal(await sql(`select status from public.jobs where id='${lastJob}'`), "published");
            assert.equal((await meta(lastJob)).open_positions, 1);
            assert.equal(
                await sql(`select count(*) from public.audit_events where action='job.reopened_after_assignment_release' and resource_id='${lastJob}'`),
                "1",
            );
            assert.equal((await claim(lastJob, teachers[9])).status, "confirmed");
            assert.equal(
                await sql(
                    `select owner_id
                     from public.chat_rooms
                     where id = '${lastRoom}'`,
                ),
                teachers[9],
            );
            await actor(
                teachers[9],
                `select public.manage_chat_member('${lastRoom}','${teachers[10]}',false)`,
            );
            assert.ok(
                await actor(
                    teachers[9],
                    `select public.send_message('${lastRoom}','Fictional reopened owner','${randomUUID()}')`,
                ),
            );
        },
    );
    await check(
        "Whole replacement releases the original only when the complete job can be confirmed",
        async () => {
            const job = await create();
            const original = await claim(job, teachers[0]);
            assert.equal(original.status, "confirmed");
            const candidate = JSON.parse(await actor(manager,
                `select public.job_replacement_candidates('${original.claim_id}','')`))
                .find(({id}) => id === teachers[1]);
            assert.equal(candidate.eligibility, "eligible");
            const version = (await meta(job)).version;
            const replace = (key = randomUUID()) => actor(manager,
                `select public.replace_job_lecturer('${original.claim_id}','${teachers[1]}',
                    ${candidate.terms_version},${version},'${key}','Fictional whole assignment handover')`)
                .then(JSON.parse);
            const event = randomUUID();
            await sql(`insert into public.personal_events(id,user_id,title,starts_at,ends_at)
                select '${event}','${teachers[1]}','Fictional overlapping lesson',starts_at,ends_at
                from public.job_sessions where job_id='${job}' order by starts_at desc limit 1`);
            assert.equal((await replace()).status, "conflict");
            assert.equal(await sql(`select status from public.job_claims where id='${original.claim_id}'`), "confirmed");
            await sql(`delete from public.personal_events where id='${event}'`);
            const key = randomUUID();
            const replacement = await replace(key);
            assert.equal(replacement.status, "confirmed");
            assert.deepEqual(await replace(key), replacement);
            assert.equal(await sql(`select status from public.job_claims where id='${original.claim_id}'`), "cancelled");
            assert.equal(await sql(`select count(*) from public.assignment_sessions
                where claim_id='${replacement.claim_id}' and released_at is null`), "2");
            assert.equal((await meta(job)).confirmed_count, 1);
            await assert.rejects(actor(manager,
                `select public.save_assignment_change(null,'${replacement.claim_id}',
                    '{"reason":"Fictional new fee request","changes":{"amount":55,"total_amount":55}}',0,'${randomUUID()}')`),
                /22023/);
        },
    );
    await check(
        "Board metadata is management/permission-only and accepted rows cannot transition by dragging or legacy API",
        async () => {
            await assert.rejects(
                actor(teachers[0], "select public.job_board()"),
                /42501/,
            );
            const board = boardResponse(
                await actor(manager, "select public.job_board()", "aal1"),
            );
            assert.ok(board.some((row) => row.can_transition === false));
            assert.ok(
                board.every(
                    (row) => row.capacity >= 1 && row.confirmed_count <= row.capacity,
                ),
            );
            const row = board.find((x) => x.confirmed_count > 0);
            await assert.rejects(
                actor(
                    manager,
                    `select public.manage_job_offer('${row.id}','published',${row.version},'${randomUUID()}')`,
                    "aal1",
                ),
                /Cancel confirmed/,
            );
            await assert.rejects(
                actor(
                    manager,
                    `select public.set_job_status('${row.id}','published')`,
                    "aal1",
                ),
                /frozen/,
            );
        },
    );
});
console.log(`${checks} job capacity PostgreSQL checks passed.`);
