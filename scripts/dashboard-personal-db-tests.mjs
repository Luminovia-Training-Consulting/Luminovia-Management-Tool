/** Real PostgreSQL tests for private dashboard layout and own teaching readiness. */
import assert from "node:assert/strict";
import {randomUUID} from "node:crypto";
import {quoteSql as q, withTestDatabase} from "./testing/database.mjs";
import {assertLmsResponse} from "./testing/premium-lms-contract.mjs";

await withTestDatabase("dashboard_personal", async ({sql, actor}) => {
    const [teacher, peer, admin] = Array.from({length: 3}, randomUUID);
    const widgets = [
        "teaching_day",
        "activity",
        "contracts",
        "files",
        "followups",
    ];
    const rpc = async (who, name, args = []) => {
        const result = JSON.parse(await actor(who, `select public.${name}(${args.join(",")})`));
        if (name === "dashboard_preferences" || name === "save_dashboard_preferences")
            assertLmsResponse(name, result);
        return result;
    };
    let checks = 0;
    const check = async (name, run) => {
        await run();
        checks++;
        console.log(`PASS ${name}`);
    };
    await sql(`insert into auth.users(id, email)
               values ${[teacher, peer, admin].map((id) => `(${q(id)},${q(id + "@example.invalid")})`).join(",")};
    insert into public.user_roles(user_id,role) values(${q(teacher)},'lecturer'),(${q(peer)},'lecturer'),(${q(admin)},'admin');`);
    await check(
        "Private defaults and grants deny direct access and anonymous execution",
        async () => {
            assert.deepEqual(await rpc(teacher, "dashboard_preferences"), {
                widget_order: widgets,
                hidden_widgets: [],
                version: 0,
            });
            await assert.rejects(
                actor(teacher, "select * from private.dashboard_preferences"),
                /permission denied/,
            );
            await assert.rejects(
                actor(admin, "select * from private.teaching_preparation", "aal1"),
                /permission denied/,
            );
            assert.equal(
                await sql(
                    "select has_function_privilege('anon','public.dashboard_preferences()','execute')",
                ),
                "f",
            );
            assert.equal(
                await sql(
                    "select has_function_privilege('anon','public.teaching_day()','execute')",
                ),
                "f",
            );
        },
    );
    const payload = {
        widget_order: [...widgets].reverse(),
        hidden_widgets: ["contracts"],
    };
    await check(
        "Saved order survives another call while peer and administrator remain private",
        async () => {
            assert.equal(
                (
                    await rpc(teacher, "save_dashboard_preferences", [
                        q(JSON.stringify(payload)),
                        "0",
                    ])
                ).version,
                1,
            );
            assert.deepEqual(await rpc(teacher, "dashboard_preferences"), {
                ...payload,
                version: 1,
            });
            assert.deepEqual(
                (await rpc(peer, "dashboard_preferences")).hidden_widgets,
                [],
            );
            assert.deepEqual(
                (await rpc(admin, "dashboard_preferences")).widget_order,
                widgets,
            );
        },
    );
    await check(
        "Malformed sets and forged actor properties never mutate the saved layout",
        async () => {
            for (const bad of [
                {...payload, user_id: peer},
                {
                    ...payload,
                    widget_order: ["files", "files", "files", "files", "files"],
                },
                {...payload, hidden_widgets: ["unknown"]},
                {...payload, hidden_widgets: ["files", "files"]},
                {...payload, hidden_widgets: [42]},
            ]) {
                await assert.rejects(
                    rpc(teacher, "save_dashboard_preferences", [
                        q(JSON.stringify(bad)),
                        "1",
                    ]),
                    /22023/,
                );
            }
            assert.equal((await rpc(teacher, "dashboard_preferences")).version, 1);
        },
    );
    await check(
        "Actual concurrent writes produce exactly one CAS winner",
        async () => {
            const results = await Promise.allSettled([
                rpc(teacher, "save_dashboard_preferences", [
                    q(JSON.stringify(payload)),
                    "1",
                ]),
                rpc(teacher, "save_dashboard_preferences", [
                    q(JSON.stringify({...payload, hidden_widgets: []})),
                    "1",
                ]),
            ]);
            assert.equal(results.filter((r) => r.status === "fulfilled").length, 1);
            assert.match(
                results.find((r) => r.status === "rejected").reason.message,
                /PT409/,
            );
            assert.equal((await rpc(teacher, "dashboard_preferences")).version, 2);
        },
    );
    const day =
        "((now() at time zone 'Europe/Berlin')::date::timestamp at time zone 'Europe/Berlin')";
    const fixtures = [];

    async function assignment(
        who,
        title,
        starts,
        ends,
        {released = false, cancelled = false, courseRun = null} = {},
    ) {
        const job = randomUUID(),
            claim = randomUUID(),
            session = randomUUID();
        await sql(`insert into public.jobs(id,title,customer_name,delivery_type,status,location,amount,currency,rate_unit,total_amount,terms,course_run_id) values(${q(job)},${q(title)},'Fictional teaching client','online','filled','https://example.invalid/class',100,'EUR','fixed_total',100,'Fictional terms',${courseRun ? q(courseRun) : "null"});
      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,amount,currency,rate_unit,total_amount,terms,terms_version) values(${q(claim)},${q(job)},${q(who)},${q(randomUUID())},${q(cancelled ? "cancelled" : "confirmed")},100,'EUR','fixed_total',100,'Fictional terms',1);
      insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at,released_at) values(${q(session)},${q(claim)},${q(who)},${starts},${ends},${released ? "now()" : "null"});`);
        const result = {job, claim, session};
        fixtures.push(result);
        return result;
    }

    const current = await assignment(
        teacher,
        "Own current course",
        `${day}+interval '9 hours'`,
        `${day}+interval '10 hours'`,
    );
    const crossing = await assignment(
        teacher,
        "Own midnight course",
        `${day}+interval '23 hours 30 minutes'`,
        `${day}+interval '24 hours 30 minutes'`,
    );
    await assignment(
        teacher,
        "Ends exactly at day start",
        `${day}-interval '2 hours'`,
        day,
    );
    await assignment(
        teacher,
        "Starts exactly next day",
        `${day}+interval '25 hours'`,
        `${day}+interval '26 hours'`,
    );
    const released = await assignment(
        teacher,
        "Released course",
        `${day}+interval '11 hours'`,
        `${day}+interval '12 hours'`,
        {released: true},
    );
    const cancelled = await assignment(
        teacher,
        "Cancelled course",
        `${day}+interval '13 hours'`,
        `${day}+interval '14 hours'`,
        {cancelled: true},
    );
    await assignment(
        peer,
        "Foreign private course",
        `${day}+interval '9 hours'`,
        `${day}+interval '10 hours'`,
    );
    await sql(`insert into public.documents(owner_id,uploaded_by,scope,kind,job_id,original_name,mime_type,size_bytes,status,client_id) values
    (${q(teacher)},${q(teacher)},'job_after','material',${q(current.job)},'Permitted handout.pdf','application/pdf',1,'clean',${q(randomUUID())}),
    (${q(teacher)},${q(teacher)},'job_after','material',${q(current.job)},'Quarantined handout.pdf','application/pdf',1,'quarantined',${q(randomUUID())});`);
    await check(
        "Teaching day returns only own committed active sessions and permitted clean files",
        async () => {
            const today = await rpc(teacher, "teaching_day");
            assert.equal(today.time_zone, "Europe/Berlin");
            assert.equal(
                today.day,
                await sql("select (now() at time zone 'Europe/Berlin')::date"),
            );
            assert.deepEqual(
                today.sessions.map((s) => s.id),
                [current.session, crossing.session],
            );
            assert.deepEqual(
                today.sessions[0].documents.map((d) => d.name),
                ["Permitted handout.pdf"],
            );
            assert.ok(!JSON.stringify(today).includes("amount"));
            assert.ok(!JSON.stringify(today).includes("contacts"));
            assert.equal((await rpc(admin, "teaching_day")).sessions.length, 0);
        },
    );
    await check(
        "Personal checklist persists without granting a peer or admin assignment access",
        async () => {
            assert.equal(
                (
                    await rpc(teacher, "save_teaching_preparation", [
                        q(current.claim),
                        q("materials_ready"),
                        "true",
                        "0",
                    ])
                ).materials_ready,
                true,
            );
            const item = (await rpc(teacher, "teaching_day")).sessions[0];
            assert.equal(item.preparation.version, 1);
            assert.equal(item.preparation.materials_ready, true);
            for (const who of [peer, admin])
                await assert.rejects(
                    rpc(who, "save_teaching_preparation", [
                        q(current.claim),
                        q("materials_ready"),
                        "false",
                        "1",
                    ]),
                    /42501/,
                );
            await assert.rejects(
                rpc(teacher, "save_teaching_preparation", [
                    q(current.claim),
                    q("materials_ready"),
                    "false",
                    "0",
                ]),
                /40001/,
            );
            await assert.rejects(
                rpc(teacher, "save_teaching_preparation", [
                    q(current.claim),
                    q("arbitrary"),
                    "true",
                    "1",
                ]),
                /22023/,
            );
        },
    );
    await check(
        "Released history and cancelled claims cannot receive new preparation acknowledgements",
        async () => {
            for (const fixture of [released, cancelled]) {
                await assert.rejects(
                    rpc(teacher, "save_teaching_preparation", [
                        q(fixture.claim),
                        q("materials_ready"),
                        "true",
                        "0",
                    ]),
                    /42501/,
                );
                assert.equal(
                    await sql(
                        `select count(*) from private.teaching_preparation where claim_id=${q(fixture.claim)}`,
                    ),
                    "0",
                );
            }
        },
    );
    await check(
        "Shared teaching-day slots retain stable bounded previews and exact current file totals",
        async () => {
            const [organisation, template, run, nextSession] = Array.from({length: 4}, randomUUID);
            await sql(`insert into public.organisations(id,name) values (${q(organisation)},'Fictional teaching company');
                insert into public.course_templates(id,title) values (${q(template)},'Fictional teaching template');
                insert into public.course_runs(id,template_id,organisation_id)
                  values (${q(run)},${q(template)},${q(organisation)});
                insert into private.course_preparation_items(run_id,label,done)
                  values (${q(run)},'First check',true),(${q(run)},'Second check',false);`);
            await rpc(admin, "set_company_premium", [q(organisation), "true", "0", q(randomUUID())]);
            const block = await assignment(teacher, "Own split teaching block",
                `${day}+interval '15 hours'`, `${day}+interval '16 hours'`, {courseRun: run});
            const jobDocs = Array.from({length: 23}, randomUUID);
            const courseDocs = Array.from({length: 13}, randomUUID);
            const versions = courseDocs.map(() => randomUUID());
            await sql(`insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at)
                values (${q(nextSession)},${q(block.claim)},${q(teacher)},${day}+interval '16 hours',${day}+interval '17 hours');
              insert into public.documents(id,owner_id,uploaded_by,scope,kind,job_id,original_name,mime_type,size_bytes,status,client_id,created_at)
                select item.id,${q(teacher)},${q(teacher)},'job_after','material',${q(block.job)},
                  'Job material '||item.rank,'application/pdf',1,
                  case when item.rank=1 then 'quarantined' else 'clean' end,gen_random_uuid(),${day}+item.rank*interval '1 second'
                from unnest(array[${jobDocs.map(q).join(",")}]::uuid[]) with ordinality item(id,rank);
              insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
                select item.id,${q(admin)},${q(admin)},'personal','material',
                  'Course material '||item.rank,'application/pdf',1,'clean',gen_random_uuid()
                from unnest(array[${courseDocs.map(q).join(",")}]::uuid[]) with ordinality item(id,rank);
              insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
                select item.id,item.document_id,${q(admin)},gen_random_uuid(),1,'tests/'||item.id,
                  'Course material '||item.rank,'application/pdf',1,'clean',repeat('a',64)
                from unnest(array[${versions.map(q).join(",")}]::uuid[], array[${courseDocs.map(q).join(",")}]::uuid[])
                  with ordinality item(id,document_id,rank);
              insert into private.course_resources(run_id,version_id,audience,category,created_by,created_at,removed_at)
                select ${q(run)},item.id,'all','material',${q(admin)},${day}+item.rank*interval '1 second',
                  case when item.rank=1 then ${day} end
                from unnest(array[${versions.map(q).join(",")}]::uuid[]) with ordinality item(id,rank);`);
            const blockSlots = async () => (await rpc(teacher, "teaching_day")).sessions
                .filter(({job_id}) => job_id === block.job);
            const slots = await blockSlots();
            assert.deepEqual(slots.map(({id}) => id), [block.session, nextSession]);
            for (const slot of slots) {
                assert.equal(slot.document_count, 22);
                assert.deepEqual(slot.documents.map(({id}) => id), jobDocs.slice(1, 21));
                assert.equal(slot.course_resource_count, 12);
                assert.deepEqual(slot.course_resources.map(({version_id}) => version_id), versions.slice(1, 11));
                assert.deepEqual(slot.shared_preparation, {done: 1, total: 2});
            }
            await sql(`update public.documents set deleted_at=now() where id in (${q(jobDocs[1])},${q(courseDocs[1])})`);
            for (const slot of await blockSlots()) {
                assert.equal(slot.document_count, 21);
                assert.deepEqual(slot.documents.map(({id}) => id), jobDocs.slice(2, 22));
                assert.equal(slot.course_resource_count, 11);
                assert.deepEqual(slot.course_resources.map(({version_id}) => version_id), versions.slice(2, 12));
            }
        },
    );
    await check(
        "Profile time zone controls day boundaries without exposing private calendar events",
        async () => {
            await sql(
                `update public.profiles set time_zone='Australia/Brisbane' where id=${q(teacher)}`,
            );
            const today = await rpc(teacher, "teaching_day");
            assert.equal(today.time_zone, "Australia/Brisbane");
            assert.equal(
                today.day,
                await sql("select (now() at time zone 'Australia/Brisbane')::date"),
            );
            assert.ok(!JSON.stringify(today).includes("personal_events"));
        },
    );
    await check(
        "Inactive current identity cannot read or mutate personal dashboard or preparation",
        async () => {
            await sql(
                `update public.profiles set active=false where id=${q(teacher)}`,
            );
            for (const call of [
                () => rpc(teacher, "dashboard_preferences"),
                () => rpc(teacher, "teaching_day"),
                () =>
                    rpc(teacher, "save_teaching_preparation", [
                        q(current.claim),
                        q("materials_ready"),
                        "false",
                        "1",
                    ]),
            ])
                await assert.rejects(call, /42501/);
        },
    );
    console.log(`Passed ${checks} personal dashboard PostgreSQL groups.`);
});
