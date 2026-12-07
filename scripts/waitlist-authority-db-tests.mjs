/** Waitlist writes observe committed activation/role revocation after real profile
 * lock waits. UUID databases and fictional users are owned and dropped by the
 * shared fixture; no ordinary development state or real mail is accessed.
 * The explicit vulnerable control reinstalls only the original private routine
 * to prove the same suspension test rejects its pre-lock-only authorization.
 */
import { takeoverLecturerFixtures } from "./testing/takeover-fixtures.mjs";
import assert from "node:assert/strict";
import {randomUUID} from "node:crypto";
import {readFile} from "node:fs/promises";
import {quoteSql as q, withTestDatabase} from "./testing/database.mjs";

await withTestDatabase("waitlist_authority", async ({sql, actor}) => {
    if (process.env.PORTAL_WAITLIST_VULNERABLE_CONTROL === "1") {
        const source = await readFile(
            new URL(
                "../supabase/migrations/20261116091012_assignment_waitlist_and_substitution.sql",
                import.meta.url,
            ),
            "utf8",
        );
        const routine = source.match(
            /create function private\.set_job_waitlist\(.*?end;\$\$;/s,
        );
        assert.ok(routine, "The actual original routine must remain available");
        await sql(
            routine[0].replace("create function", "create or replace function"),
        );
    }
    if (process.env.PORTAL_WAITLIST_TITLE_VULNERABLE_CONTROL === "1") {
        const source = await readFile(
            new URL(
                "../supabase/migrations/20261116091534_waitlist_current_authority_after_profile_lock.sql",
                import.meta.url,
            ),
            "utf8",
        );
        const routine = source.match(
            /create or replace function private\.set_job_waitlist\(.*?end;\$\$;/s,
        );
        assert.ok(routine, "The actual pre-privacy routine must remain available");
        await sql(routine[0]);
    }
    if (process.env.PORTAL_WAITLIST_GETTER_VULNERABLE_CONTROL === "1") {
        const source = await readFile(
            new URL(
                "../supabase/migrations/20261116091012_assignment_waitlist_and_substitution.sql",
                import.meta.url,
            ),
            "utf8",
        );
        const routine = source.match(
            /create function private\.job_waitlist\(.*?end;\$\$;/s,
        );
        assert.ok(routine, "The actual original getter must remain available");
        await sql(
            routine[0].replace("create function", "create or replace function"),
        );
    }
    const [admin, waiter] = Array.from({length: 2}, randomUUID);
    await sql(`insert into auth.users(id, email) values ${[admin, waiter]
        .map((id) => `(${q(id)},${q(id + "@example.invalid")})`)
        .join(",")};
insert into public.user_roles(user_id,role)values(${q(admin)},'admin'),(${q(waiter)},'lecturer');`);
    let checks = 0;
    /** Proves a named contract only after its actual SQL assertions complete. */
    const check = async (name, run) => {
        await run();
        checks++;
        console.log(`PASS ${name}`);
    };
    /** Create a filled offer to represent one that previously allowed interest. */
    const make = async () => {
        const job = randomUUID();
        await sql(`insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms,requires_contract)
values(${q(job)},'Fictional waitlist authority','Fictional academy','online','published',1,1,'EUR','fixed_total','Fictional complete agreement',false);
insert into public.job_sessions(job_id,starts_at,ends_at)values(${q(job)},'2055-01-01T08:00:00Z','2055-01-01T09:00:00Z');`);
        // A unique teacher per target avoids unrelated calendar collisions.
        const lecturer = randomUUID();
        await sql(
            `insert into auth.users(id,email)values(${q(lecturer)},${q(lecturer + "@example.invalid")});insert into public.user_roles(user_id,role)values(${q(lecturer)},'lecturer');`,
        );
        await takeoverLecturerFixtures(sql, [lecturer]);
        const receipt = JSON.parse(
            await actor(
                lecturer,
                `select public.claim_job(${q(job)},${q(randomUUID())},1)`,
            ),
        );
        assert.equal(receipt.status, "confirmed");
        return job;
    };
    /** Represent data saved before retirement without calling the disabled write. */
    const retainInterest = (job, who = waiter) =>
        sql(`insert into private.job_waitlist(job_id,user_id) values(${q(job)},${q(who)})`);
    /** Reads only the exact fixture interest and notice that a denied call must retain. */
    const snapshot = (job) =>
        sql(`select jsonb_build_object('waitlist',(select to_jsonb(w)from private.job_waitlist w where w.job_id=${q(job)} and w.user_id=${q(waiter)}),
'notice',(select to_jsonb(n)from public.notifications n where n.user_id=${q(waiter)} and n.resource_id=${q(job)} and n.kind='job_waitlist_available'))`);
    /** Observes real server blocking rather than relying on a timing assumption. */
    const barrier = async (tag, condition) => {
        for (let attempt = 0; attempt < 100; attempt++) {
            if (
                (await sql(
                    `select exists(select 1 from pg_stat_activity where datname=current_database() and application_name=${q(tag)} and ${condition})`,
                )) === "t"
            )
                return;
            await new Promise((resolve) => setTimeout(resolve, 10));
        }
        throw new Error(
            "The actual PostgreSQL profile-lock barrier was not observed",
        );
    };
    /** The admin holds the profile change until a waiting call is observed; both
     * settle before assertions or fixture cleanup can drop their owned database. */
    const race = async (job, join, change) => {
        const revokeTag = `waitlist_revoke_${randomUUID().replaceAll("-", "")}`;
        const writeTag = `waitlist_write_${randomUUID().replaceAll("-", "")}`;
        const revoked = actor(
            admin,
            `set local application_name=${q(revokeTag)};select ${change};select pg_sleep(2)`,
            "aal1",
        );
        let writer;
        try {
            await barrier(revokeTag, "wait_event='PgSleep'");
            writer = actor(
                waiter,
                `set local application_name=${q(writeTag)};select public.set_job_waitlist(${q(job)},${join})`,
            );
            const settled = Promise.allSettled([revoked, writer]);
            await barrier(writeTag, "wait_event_type='Lock'");
            const results = await settled;
            assert.equal(results[0].status, "fulfilled");
            return results[1];
        } finally {
            await Promise.allSettled([revoked, ...(writer ? [writer] : [])]);
        }
    };
    await check(
        "A queued leave observes committed suspension and retains its exact waitlist/notification",
        async () => {
            const job = await make();
            await retainInterest(job);
            await sql(
                `insert into public.notifications(user_id,kind,resource_id)values(${q(waiter)},'job_waitlist_available',${q(job)})`,
            );
            const before = await snapshot(job);
            const result = await race(
                job,
                false,
                `public.set_user_active(${q(waiter)},false)`,
            );
            assert.equal(
                result.status,
                "rejected",
                "Completed suspension must deny the waiting write",
            );
            assert.match(result.reason.message, /42501/);
            assert.equal(await snapshot(job), before);
            await actor(
                admin,
                `select public.set_user_active(${q(waiter)},true)`,
                "aal1",
            );
        },
    );
    await check(
        "A queued join also observes committed suspension without storing interest",
        async () => {
            const job = await make();
            const before = await snapshot(job);
            const result = await race(
                job,
                true,
                `public.set_user_active(${q(waiter)},false)`,
            );
            assert.equal(result.status, "rejected");
            assert.match(result.reason.message, /42501/);
            assert.equal(await snapshot(job), before);
            await actor(
                admin,
                `select public.set_user_active(${q(waiter)},true)`,
                "aal1",
            );
        },
    );
    await check(
        "A queued join rechecks current lecturer roles after committed downgrade",
        async () => {
            const job = await make();
            const result = await race(
                job,
                true,
                `public.set_account_roles(${q(waiter)},array['guest'])`,
            );
            assert.equal(result.status, "rejected");
            assert.match(result.reason.message, /42501/);
            assert.equal(
                await sql(
                    `select count(*)from private.job_waitlist where job_id=${q(job)} and user_id=${q(waiter)}`,
                ),
                "0",
            );
            await actor(
                admin,
                `select public.set_account_roles(${q(waiter)},array['lecturer'])`,
                "aal1",
            );
        },
    );
    await check(
        "Removing every operational role revokes portal waitlist access",
        async () => {
            const job = await make();
            await retainInterest(job);
            const result = await race(
                job,
                false,
                `public.set_account_roles(${q(waiter)},array['guest'])`,
            );
            assert.equal(result.status, "rejected");
            assert.match(result.reason.message, /42501/);
            assert.equal(
                await sql(
                    `select count(*)from private.job_waitlist where job_id=${q(job)} and user_id=${q(waiter)}`,
                ),
                "1",
            );
            assert.equal(
                await sql(
                    `select count(*)from public.job_claims where job_id=${q(job)} and lecturer_id=${q(waiter)}`,
                ),
                "0",
            );
            await actor(
                admin,
                `select public.set_account_roles(${q(waiter)},array['lecturer'])`,
                "aal1",
            );
        },
    );
    /** Leave receipts contain only the requested identifier and own-state flags;
     * an empty title is accepted by the existing public receipt schema. */
    const leftReceipt = (job) => ({
        job_id: job,
        title: "",
        joined: false,
        can_join: false,
        available: false,
    });
    const [uninterestedLecturer, privateLecturer] = Array.from(
        {length: 2},
        randomUUID,
    );
    await sql(`insert into auth.users(id,email)values${[uninterestedLecturer, privateLecturer].map((id) => `(${q(id)},${q(id + "@example.invalid")})`).join(",")};
insert into public.user_roles(user_id,role)values(${q(uninterestedLecturer)},'lecturer'),(${q(privateLecturer)},'lecturer');`);
    await check(
        "Retirement rejects new joins, keeps past notices and preserves an ordinary reopened claim",
        async () => {
            const job = await make();
            await retainInterest(job);
            await sql(
                `insert into public.notifications(user_id,kind,resource_id)values(${q(waiter)},'job_waitlist_available',${q(job)})`,
            );
            const before = await snapshot(job);
            for (const who of [waiter, uninterestedLecturer]) {
                for (const target of [job, randomUUID()]) {
                    await assert.rejects(
                        actor(who, `select public.set_job_waitlist(${q(target)},true)`),
                        /0A000/,
                    );
                }
            }
            assert.deepEqual(
                JSON.parse(await actor(waiter, `select public.job_waitlist(${q(job)})`)),
                {
                    job_id: job,
                    title: "Fictional waitlist authority",
                    joined: true,
                    can_join: false,
                    available: false,
                },
            );
            assert.equal(
                JSON.parse(await actor(uninterestedLecturer, "select public.my_job_waitlist()")).length,
                0,
            );
            await assert.rejects(
                actor(uninterestedLecturer, `select public.job_waitlist(${q(job)})`),
                /42501/,
            );

            // Keep a second real historic interest with enabled job updates.
            // Reopening must preserve the first notice and send nothing to the peer.
            await retainInterest(job, uninterestedLecturer);
            const {claim, lecturer} = JSON.parse(
                await sql(`select jsonb_build_object('claim',id,'lecturer',lecturer_id) from public.job_claims where job_id=${q(job)}`),
            );
            await actor(
                lecturer,
                `select public.cancel_job_assignment(${q(claim)},'Fictional cancellation for reopening',${q(randomUUID())})`,
            );
            // Cancellation can publish an available position by itself. Use
            // an explicit draft as well to exercise the normal reopen command.
            await sql(`update public.jobs set status='draft' where id=${q(job)}`);
            const lifecycleVersion = await sql(`select lifecycle_version from public.jobs where id=${q(job)}`);
            await actor(
                admin,
                `select public.manage_job_offer(${q(job)},'reopen',${lifecycleVersion},${q(randomUUID())},'{"reason":"Fictional offer reopened"}')`,
                "aal1",
            );
            assert.equal(await snapshot(job), before);
            assert.equal(
                await sql(`select count(*) from public.notifications where kind='job_waitlist_available' and resource_id=${q(job)}`),
                "1",
            );
            assert.equal(
                await sql(`select count(*) from private.job_waitlist where job_id=${q(job)}`),
                "2",
            );
            await takeoverLecturerFixtures(sql, [uninterestedLecturer]);
            const receipt = JSON.parse(
                await actor(
                    uninterestedLecturer,
                    `select public.claim_job(${q(job)},${q(randomUUID())},1)`,
                ),
            );
            assert.equal(receipt.status, "confirmed");
        },
    );
    /** Private test jobs have no actual accepted assignments or customer records. */
    const privateJob = async (status) => {
        const job = randomUUID();
        await sql(`insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms,requires_contract)
values(${q(job)},'Fictional confidential private title','Fictional private academy','online',${q(status)},1,1,'EUR','fixed_total','Fictional private terms',false);`);
        return job;
    };
    await check(
        "Uninterested lecturer withdrawals reveal no draft, archived or unknown job metadata",
        async () => {
            const jobs = [
                await privateJob("draft"),
                await privateJob("archived"),
                randomUUID(),
            ];
            for (const who of [uninterestedLecturer, privateLecturer]) {
                for (const job of jobs) {
                    assert.equal(
                        await actor(
                            who,
                            `select count(*)from public.jobs where id=${q(job)}`,
                        ),
                        "0",
                    );
                    assert.equal(
                        await sql(
                            `select count(*)from private.job_waitlist where job_id=${q(job)} and user_id=${q(who)}`,
                        ),
                        "0",
                    );
                    assert.deepEqual(
                        JSON.parse(
                            await actor(
                                who,
                                `select public.set_job_waitlist(${q(job)},false)`,
                            ),
                        ),
                        leftReceipt(job),
                    );
                    assert.deepEqual(
                        JSON.parse(
                            await actor(
                                who,
                                `select public.set_job_waitlist(${q(job)},false)`,
                            ),
                        ),
                        leftReceipt(job),
                    );
                }
            }
        },
    );
    await check(
        "Unknown identifiers clean only the caller's stale notice without exposing existence or another account",
        async () => {
            const job = randomUUID();
            await sql(
                `insert into public.notifications(user_id,kind,resource_id)values(${q(uninterestedLecturer)},'job_waitlist_available',${q(job)}),(${q(privateLecturer)},'job_waitlist_available',${q(job)})`,
            );
            const foreign = await sql(
                `select to_jsonb(n)from public.notifications n where user_id=${q(privateLecturer)}and resource_id=${q(job)}`,
            );
            assert.deepEqual(
                JSON.parse(
                    await actor(
                        uninterestedLecturer,
                        `select public.set_job_waitlist(${q(job)},false)`,
                    ),
                ),
                leftReceipt(job),
            );
            assert.equal(
                await sql(
                    `select count(*)from public.notifications where user_id=${q(uninterestedLecturer)}and resource_id=${q(job)}`,
                ),
                "0",
            );
            assert.equal(
                await sql(
                    `select to_jsonb(n)from public.notifications n where user_id=${q(privateLecturer)}and resource_id=${q(job)}`,
                ),
                foreign,
            );
        },
    );
    await check(
        "Null and malformed job identifiers never produce a malformed public receipt",
        async () => {
            for (const who of [uninterestedLecturer, privateLecturer]) {
                await assert.rejects(
                    actor(who, "select public.set_job_waitlist(null,false)"),
                    /42501/,
                );
                await assert.rejects(
                    actor(who, "select public.set_job_waitlist('malformed-uuid',false)"),
                    /22P02/,
                );
            }
        },
    );
    await check(
        "Removing every operational role revokes reads and preserves existing interest",
        async () => {
            for (const status of ["draft", "archived"]) {
                const job = await privateJob("filled");
                await sql(
                    `insert into public.job_sessions(job_id,starts_at,ends_at)values(${q(job)},'2056-01-01T08:00:00Z','2056-01-01T09:00:00Z')`,
                );
                await retainInterest(job, privateLecturer);
                await sql(
                    `update public.jobs set status=${q(status)},title='Fictional newly private changed title'where id=${q(job)}`,
                );
                assert.equal(
                    await actor(
                        privateLecturer,
                        `select count(*)from public.jobs where id=${q(job)}`,
                    ),
                    "0",
                );
                assert.equal(
                    JSON.parse(
                        await actor(
                            privateLecturer,
                            `select public.job_waitlist(${q(job)})`,
                        ),
                    ).title,
                    "",
                );
                const ownList = JSON.parse(
                    await actor(privateLecturer, "select public.my_job_waitlist()"),
                );
                assert.equal(ownList.find((item) => item.job_id === job).title, "");
                await actor(
                    admin,
                    `select public.set_account_roles(${q(privateLecturer)},array['guest'])`,
                    "aal1",
                );
                await assert.rejects(
                    actor(privateLecturer, `select public.job_waitlist(${q(job)})`),
                    /42501/,
                );
                await assert.rejects(
                    actor(privateLecturer, "select public.my_job_waitlist()"),
                    /42501/,
                );
                await assert.rejects(
                    actor(privateLecturer, `select public.set_job_waitlist(${q(job)},false)`),
                    /42501/,
                );
                assert.equal(
                    await sql(
                        `select count(*)from private.job_waitlist where job_id=${q(job)}and user_id=${q(privateLecturer)}`,
                    ),
                    "1",
                );
                await actor(
                    admin,
                    `select public.set_account_roles(${q(privateLecturer)},array['lecturer'])`,
                    "aal1",
                );
            }
        },
    );
    console.log(`${checks} actual waitlist authority PostgreSQL groups passed.`);
});