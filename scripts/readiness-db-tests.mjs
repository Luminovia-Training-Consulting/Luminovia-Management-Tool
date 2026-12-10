/** Actual PostgreSQL preparation projections and authorisation. Native Auth,
 * scanned binary delivery and browser acceptance are separate gates. */
import { takeoverLecturerFixtures } from "./testing/takeover-fixtures.mjs";
import assert from "node:assert/strict";
import {randomUUID} from "node:crypto";
import {quoteSql, withTestDatabase} from "./testing/database.mjs";
import {assertLmsResponse} from "./testing/premium-lms-contract.mjs";

const admin = "e8000000-0000-4000-8000-000000000001";
const teacher = "e8000000-0000-4000-8000-000000000002";
const peer = "e8000000-0000-4000-8000-000000000003";
const participant = "e8000000-0000-4000-8000-000000000004";
const otherCustomer = "e8000000-0000-4000-8000-000000000005";
let checks = 0;
await withTestDatabase("course_readiness", async ({sql, actor}) => {
    await sql(
        `insert into auth.users(id, email)
         values ('${admin}', 'readiness-admin@example.invalid'),
                ('${teacher}', 'readiness-teacher@example.invalid'),
                ('${peer}', 'readiness-peer@example.invalid'),
                ('${participant}', 'readiness-participant@example.invalid'),
                ('${otherCustomer}', 'readiness-client@example.invalid');
        insert into public.user_roles(user_id, role)
        values ('${admin}', 'admin'),
               ('${teacher}', 'lecturer'),
               ('${peer}', 'lecturer'),
               ('${participant}', 'participant'),
               ('${otherCustomer}', 'client');`,
    );
    await takeoverLecturerFixtures(sql, [teacher, peer]);
    const topic = randomUUID();
    await sql(
        `insert into public.topics(id, label_de, label_en, kind)
         values ('${topic}', 'Fiktive Bereitschaft', 'Fictional readiness', 'topic');
        insert into public.lecturer_topics(user_id, topic_id, verified)
        values ('${teacher}', '${topic}', true),
               ('${peer}', '${topic}', true)`,
    );
    const check = async (name, fn) => {
        await fn();
        checks++;
        console.log(`PASS ${name}`);
    };
    await check("Readiness list keeps unscheduled, overlapping and exact-cutoff courses in schedule order", async () => {
        const [organisation, template, empty, historic, boundary, overlap, upcoming, archived] =
            Array.from({length: 8}, randomUUID);
        // Keep writes and the read in one transaction so the 30-day cutoff is exact.
        const lists = JSON.parse(await sql(`begin;
            insert into public.organisations(id,name) values ('${organisation}','Fictional readiness dates');
            insert into public.course_templates(id,title,syllabus) values ('${template}','Readiness dates','Date boundaries');
            insert into public.course_runs(id,template_id,organisation_id)
              select id,'${template}','${organisation}' from unnest(array[
                '${empty}','${historic}','${boundary}','${overlap}','${upcoming}','${archived}']::uuid[]) id;
            update public.course_runs set archived_at=now() where id='${archived}';
            insert into public.course_sessions(course_run_id,starts_at,ends_at) values
              ('${historic}',now()-interval '31 days',now()-interval '30 days 1 second'),
              ('${boundary}',now()-interval '31 days',now()-interval '30 days'),
              ('${overlap}',now()-interval '40 days',now()-interval '29 days'),
              ('${overlap}',now()-interval '32 days',now()-interval '31 days'),
              ('${upcoming}',now()+interval '1 day',now()+interval '2 days');
            insert into private.course_readiness_settings(course_run_id,instructions)
              values ('${upcoming}',repeat('Fictional details. ',500));
            set local role authenticated;
            set local request.jwt.claims=${quoteSql(JSON.stringify({sub:admin,aal:"aal1",role:"authenticated"}))};
            select jsonb_build_object('full', public.course_readiness(),
              'compact', public.course_readiness_overview(false), 'past', public.course_readiness_overview(true));
            rollback;`));
        const ids = (list) => list.map(({id}) => id);
        assert.deepEqual(ids(lists.full), [empty, overlap, boundary, upcoming]);
        assert.deepEqual(ids(lists.past), ids(lists.full));
        assert.deepEqual(ids(lists.compact), [empty, upcoming]);
        assertLmsResponse("course_readiness_overview", lists.compact);
        for (const card of lists.past) {
            const detail = lists.full.find(({id}) => id === card.id);
            assert.equal(card.status, detail.status);
            assert.equal(card.percentage, detail.percentage);
            assert.equal(card.applicable_count, detail.applicable_count);
            assert.equal(card.completed_count, detail.completed_count);
            assert.equal(card.is_mine, false);
            assert.deepEqual(card.checks, detail.checks.map(({code,applicable,complete,responsible}) =>
                ({code,applicable,complete,responsible})));
            for (const field of ["settings", "meeting_url", "tasks", "documents", "jobs", "lecturers", "prepared_days"])
                assert.equal(card[field], undefined);
        }
        assert.ok(Buffer.byteLength(JSON.stringify(lists.past)) < Buffer.byteLength(JSON.stringify(lists.full)) / 3);
    });
    const read = async (who, run = null, aal = "aal1") => {
        const result = JSON.parse(await actor(
            who, `select public.course_readiness(${run ? quoteSql(run) : ""})`, aal,
        ));
        assertLmsResponse("course_readiness", result);
        return result;
    };
    const snap = async (run, who = admin, aal = "aal1") =>
        (await read(who, run, aal))[0];
    const receipt = async (name, request) => {
        const result = await request;
        assertLmsResponse(name, result);
        return result;
    };
    const testCheck = (state, code) =>
        state.checks.find((item) => item.code === code);
    const settings = (overrides = {}) => ({
        materials_required: true,
        customer_required: true,
        contact_required: true,
        agreement_required: true,
        instructions_required: false,
        instructions: "",
        meeting_url: "https://meeting.example.invalid/fictional-room",
        preparation_deadline: null,
        ...overrides,
    });
    const save = async (
        run,
        values = settings(),
        version,
        key = randomUUID(),
        who = admin,
        aal = "aal1",
    ) =>
        receipt("save_readiness_settings", actor(
            who,
            `select public.save_readiness_settings('${run}',${quoteSql(JSON.stringify(values))}::jsonb,${version ?? (await snap(run)).settings.version},'${key}')`,
            aal,
        ));
    const confirm = async (run, version, key = randomUUID()) =>
        receipt("confirm_course_sessions", actor(
            admin,
            `select public.confirm_course_sessions('${run}',${version ?? (await snap(run)).settings.version},'${key}')`,
            "aal1",
        ));
    const file = async (
        owner,
        {
            scope = "personal",
            kind = "contract",
            job = null,
            room = null,
            status = "clean",
            name = "Fictional preparation.pdf",
        } = {},
    ) => {
        const id = randomUUID(),
            version = randomUUID(),
            key = randomUUID();
        await sql(
            `insert into public.documents(id, owner_id, uploaded_by, scope, kind, job_id, room_id, original_name, mime_type, size_bytes, status, client_id)
             values ('${id}', '${owner}', '${owner}', ${quoteSql(scope)}, ${quoteSql(kind)}, ${job ? quoteSql(job) : "null"}, ${room ? quoteSql(room) : "null"}, ${quoteSql(name)}, 'application/pdf', 100, ${quoteSql(status)}, '${key}');
            insert into public.document_versions(id, document_id, uploaded_by, client_id, version, object_path, original_name, mime_type, size_bytes, status, sha256)
            values ('${version}', '${id}', '${owner}', '${key}', 1, 'readiness/${version}', ${quoteSql(name)}, 'application/pdf', 100, ${quoteSql(status)}, repeat('a', 64));
            update public.documents
            set current_version_id='${version}'
            where id = '${id}'`,
        );
        return {id, version};
    };
    for (const who of [teacher, peer]) {
        const contractFile = await file(who);
        await actor(
            admin,
            `select public.register_executed_contract('${who}','Fictional executed agreement','${contractFile.version}','2020-01-01',null,'master',null,'${randomUUID()}')`,
            "aal1",
        );
    }
    let day = 1;
    const create = async ({
                              claimed = true,
                              prepared = true,
                              material = true,
                              teachingOutline = true,
                              contact = true,
                              configured = true,
                              requiresContract = true,
                              topics = true,
                              onsite = false,
                          } = {}) => {
        const payload = {
            title: "Fictional preparation course",
            customer_name: "Fictional readiness organisation",
            delivery_type: onsite ? "onsite" : "online",
            location: onsite ? "Fictional teaching room" : "",
            time_zone: "Europe/Berlin",
            status: "published",
            amount: 101.01,
            total_amount: 202.02,
            currency: "EUR",
            rate_unit: "per_day",
            terms: "Fictional accepted immutable compensation",
            requires_contract: requiresContract,
            topic_ids: topics ? [topic] : [],
            sessions: [1, 2].map((n) => ({
                starts_at: new Date(Date.UTC(2039, 0, day + n, 8)).toISOString(),
                ends_at: new Date(Date.UTC(2039, 0, day + n, 9)).toISOString(),
            })),
        };
        day += 3;
        const job = await actor(
            admin,
            `select public.create_job(${quoteSql(JSON.stringify(payload))}::jsonb)`,
            "aal1",
        );
        const run = await sql(
            `select course_run_id
             from public.jobs
             where id = '${job}'`,
        );
        await sql(`update public.course_runs
                   set published= true
                   where id = '${run}'`);
        assert.equal(
            await sql(
                `select delivery_type
                 from public.course_runs
                 where id = '${run}'`,
            ),
            onsite ? "onsite" : "online",
        );
        assert.equal(
            await sql(`select venue
                       from public.course_runs
                       where id = '${run}'`),
            onsite ? "Fictional teaching room" : "",
        );
        const organisation = await sql(
            `select organisation_id
             from public.course_runs
             where id = '${run}'`,
        );
        if (contact)
            await sql(
                `insert into public.organisation_contacts(organisation_id, name, email, notes)
                 values ('${organisation}', 'Fictional private contact', 'private-contact@example.invalid', 'Fictional restricted contact note')`,
            );
        let claim;
        if (claimed) {
            const hasOffers =
                (await sql(
                    "select to_regprocedure('public.job_offers()') is not null",
                )) === "t";
            const offeredVersion = await actor(
                teacher,
                hasOffers
                    ? `select item ->>'terms_version'
                       from jsonb_array_elements(public.job_offers()) item
                       where item->>'id'='${job}'`
                    : `select terms_version
                       from public.jobs
                       where id = '${job}'`,
            );
            claim = JSON.parse(
                await actor(
                    teacher,
                    `select public.claim_job('${job}','${randomUUID()}',${offeredVersion})`,
                ),
            );
            assert.equal(claim.status, "confirmed");
            if (teachingOutline) {
                const outline = await file(teacher, {kind: "material", name: "Fictional ready fixture outline.pdf"});
                await actor(teacher, `select public.save_course_teaching_outline('${run}','${outline.version}',0)`);
            }
            if (prepared) {
                await actor(teacher, `select public.confirm_course_without_exam('${run}',0)`);
                for (const item of (await snap(run, teacher)).prepared_days) {
                    await actor(teacher, `select public.mark_course_day_prepared('${run}','${item.day}','${item.schedule_key}')`);
                }
            }

        }
        const document = material
            ? await file(admin, {scope: "job_after", kind: "material", job})
            : null;
        if (configured) {
            await save(run);
            await confirm(run);
            if (claimed && prepared) {
                const access = (await snap(run, teacher)).access_checks[0];
                await actor(teacher, `select public.set_course_access_prepared('${run}','${access.access_key}',true)`);
            }
        }
        return {job, run, organisation, claim: claim?.claim_id, document};
    };

    await check("Dashboard reads the exact current assignment's first outstanding readiness check", async () => {
        const {job, run, claim} = await create({prepared: false, configured: false});
        const next = async (who, selected = job) => JSON.parse(await actor(who,
            `select coalesce(public.dashboard_next_course_preparation(${quoteSql(selected)}),'null'::jsonb)`,
        ));
        const incomplete = (await snap(run, teacher)).checks.filter(({applicable, complete}) => applicable && !complete);
        const first = incomplete.find(({blocking}) => blocking) ?? incomplete[0];
        assert.ok(first);
        assert.deepEqual(await next(teacher), {id: run, step: {code: first.code, responsible: first.responsible}});
        assert.equal(await next(peer), null);
        assert.equal(await next(admin), null);
        assert.equal(await next(teacher, randomUUID()), null);
        const ready = await create();
        assert.deepEqual(await next(teacher, ready.job), {id: ready.run, step: null});
        await sql(`update public.assignment_sessions set released_at=now() where claim_id=${quoteSql(claim)}`);
        assert.equal(await next(teacher), null);
    });

    await check(
        "Mandatory defaults never mark an unassigned or unconfirmed course ready",
        async () => {
            const {run} = await create({
                claimed: false,
                configured: false,
                material: false,
                contact: false,
            });
            const state = await snap(run);
            assert.equal(state.status, "blocked");
            assert.ok(state.percentage < 100);
            assert.deepEqual(state.checks.filter((item) => item.applicable).map((item) => item.code), ["exam", "delivery", "sessions", "contact"]);
            assert.equal(testCheck(state, "delivery").complete, false);
            assert.equal(state.settings.version, 0);
            await assert.rejects(snap(run, peer, "aal1"), /42501/);
            assert.deepEqual(await read(peer), []);
            await assert.rejects(read(participant, run), /42501/);
        },
    );
    await check(
        "Confirmed complete course reaches derived 100% with immutable accepted compensation",
        async () => {
            const {run, claim} = await create({teachingOutline: false});
            const before = await sql(
                `select to_jsonb(c) from public.job_claims c where id='${claim}'`,
            );
            const missingOutline = await snap(run);
            assert.equal(testCheck(missingOutline, "teaching_outline").complete, false);
            assert.ok(missingOutline.percentage < 100);
            assert.equal(missingOutline.teaching_outlines[0].document, null);
            const outline = await file(teacher, {kind: "material", name: "Fictional teaching outline.pdf"});
            const replacement = await file(teacher, {kind: "material", name: "Updated fictional outline.pdf"});
            const foreign = await file(peer, {kind: "material"});
            const rejected = await file(teacher, {kind: "material", status: "rejected"});
            const saveOutline = (who, version, revision) => actor(who,
                `select public.save_course_teaching_outline('${run}','${version}',${revision})`);
            const readOutline = (who, version) => actor(who,
                `select public.course_teaching_outline_access('${run}','${version}')`);
            await assert.rejects(saveOutline(peer, foreign.version, 0), /42501/);
            await assert.rejects(saveOutline(teacher, foreign.version, 0), /42501/);
            await assert.rejects(saveOutline(teacher, rejected.version, 0), /42501/);
            await assert.rejects(saveOutline(admin, outline.version, 0), /42501/);
            assert.equal(await saveOutline(teacher, outline.version, 0), "1");
            assert.equal(await saveOutline(teacher, outline.version, 0), "1");
            await assert.rejects(saveOutline(teacher, replacement.version, 0), /PT409/);
            const metadata = JSON.parse(await readOutline(admin, outline.version));
            assert.equal(metadata.version_id, outline.version);
            assert.equal(metadata.name, "Fictional teaching outline.pdf");
            assert.equal(metadata.object_path, undefined);
            await assert.rejects(readOutline(peer, outline.version), /42501/);
            await assert.rejects(readOutline(participant, outline.version), /42501/);
            assert.equal(await saveOutline(teacher, replacement.version, 1), "2");
            await assert.rejects(readOutline(admin, outline.version), /42501/);
            assert.equal(JSON.parse(await readOutline(teacher, replacement.version)).name, "Updated fictional outline.pdf");
            const state = await snap(run);
            assert.equal(testCheck(state, "teaching_outline").complete, true);
            assert.equal(state.status, "ready");
            assert.equal(state.percentage, 100);
            assert.equal(
                state.checks.filter((c) => c.applicable).length,
                state.applicable_count,
            );
            const taught = await snap(run, teacher);
            assert.equal(taught.can_manage, false);
            assert.equal(taught.can_acknowledge, true);
            assert.deepEqual(taught.responsible_people, []);
            assert.equal(testCheck(taught, "agreement"), undefined);
            assert.equal(testCheck(state, "agreement"), undefined);
            assert.deepEqual(
                state.responsible_people.map(({id, acknowledged}) => [id, acknowledged]),
                [[teacher, false], [admin, undefined]],
            );
            assert.equal(
                await sql(
                    `select to_jsonb(c) from public.job_claims c where id='${claim}'`,
                ),
                before,
            );
        },
    );
    await check(
        "Online meeting and physical venue apply according to actual delivery mode",
        async () => {
            const online = await create();
            await save(online.run, settings({meeting_url: ""}));
            assert.equal(
                testCheck(await snap(online.run), "delivery").complete,
                false,
            );
            const onsite = await create({onsite: true});
            await save(onsite.run, settings({meeting_url: ""}));
            assert.equal(
                testCheck(await snap(onsite.run), "delivery").complete,
                true,
            );
            await sql(
                `update public.course_runs set venue='' where id='${onsite.run}'`,
            );
            assert.equal(
                testCheck(await snap(onsite.run), "delivery").complete,
                false,
            );
            await assert.rejects(
                save(online.run, settings({meeting_url: "javascript:alert(1)"})),
                /22023/,
            );
            await assert.rejects(
                save(
                    online.run,
                    settings({meeting_url: "https://user:password@example.invalid/"}),
                ),
                /22023/,
            );
            await assert.rejects(
                save(online.run, settings({meeting_url: "https://?missing-host"})),
                /22023/,
            );
            await assert.rejects(
                save(
                    online.run,
                    settings({meeting_url: "https://meeting.example.invalid:99999/"}),
                ),
                /22023/,
            );
            await sql(
                `update public.course_runs set venue='https://?missing-host' where id='${online.run}'`,
            );
            assert.equal(
                testCheck(await snap(online.run), "delivery").complete,
                false,
            );
        },
    );
    await check(
        "Qualification changes do not add a course-start step to an accepted assignment",
        async () => {
            const {run} = await create();
            await actor(
                admin,
                `select public.verify_lecturer_topic('${teacher}','${topic}',false,null)`,
                "aal1",
            );
            assert.equal((await snap(run)).status, "ready");
            await actor(
                admin,
                `select public.verify_lecturer_topic('${teacher}','${topic}',true,'2038-01-01')`,
                "aal1",
            );
            assert.equal((await snap(run)).status, "ready");
            await actor(
                admin,
                `select public.verify_lecturer_topic('${teacher}','${topic}',true,null)`,
                "aal1",
            );
            assert.equal((await snap(run)).status, "ready");
            await actor(
                teacher,
                `delete from public.lecturer_topics where user_id='${teacher}' and topic_id='${topic}'`,
            );
            assert.equal((await snap(run)).status, "ready");
            await actor(
                teacher,
                `insert into public.lecturer_topics(user_id,topic_id) values('${teacher}','${topic}')`,
            );
            assert.equal((await snap(run)).status, "ready");
        },
    );
    await check(
        "Accepted course readiness excludes agreement validity and private contracts",
        async () => {
            const {run} = await create();
            const contract = await sql(
                `select id from public.contracts where user_id='${teacher}' order by version desc limit 1`,
            );
            await actor(
                admin,
                `select public.set_contract_status('${contract}','expired')`,
                "aal1",
            );
            const state = await snap(run, teacher, "aal1");
            assert.equal(testCheck(state, "agreement"), undefined);
            assert.ok(!JSON.stringify(state).includes(contract));
            assert.ok(!JSON.stringify(state).includes("document_sha256"));
            await actor(
                admin,
                `select public.set_contract_status('${contract}','active')`,
                "aal1",
            );
            assert.equal((await snap(run)).status, "ready");
        },
    );
    await check(
        "The document list requires a clean current file accessible to the assigned lecturer",
        async () => {
            const {run, job, document} = await create();
            await sql(
                `update public.documents set status='quarantined' where id='${document.id}'`,
            );
            assert.equal((await snap(run, teacher)).documents.length > 0, false);
            const unrelated = await file(admin, {
                kind: "cv",
                name: "Fictional confidential CV.pdf",
            });
            assert.equal((await snap(run, teacher)).documents.length > 0, false);
            await sql(
                `update public.documents set status='clean' where id='${document.id}';update public.document_versions set status='scan_error' where id='${document.version}'`,
            );
            assert.equal((await snap(run, teacher)).documents.length > 0, false);
            await sql(
                `update public.document_versions set status='clean' where id='${document.version}'`,
            );
            assert.equal((await snap(run, teacher)).documents.length > 0, true);
            const state = await snap(run, teacher, "aal1");
            assert.ok(!JSON.stringify(state).includes("confidential CV"));
            assert.ok(state.documents.some((d) => d.id === document.id));
            const room = await sql(
                `select id from public.chat_rooms where job_id='${job}'`,
            );
            const roomDocument = await file(teacher, {scope: "room", kind: "chat", room});
            // Guard the list's actual ACL entry point against unrelated records.
            // This detects the former broad scan without a machine-dependent timing test.
            const documents = await sql(
                `begin;
                 alter function private.can_access_document(uuid) rename to readiness_test_document_acl;
                 create function private.can_access_document(p_id uuid) returns boolean
                 language plpgsql stable security definer set search_path='' as $$
                 begin
                   if p_id = '${unrelated.id}' then
                     raise exception 'Readiness evaluated an unrelated private document';
                   end if;
                   return private.readiness_test_document_acl(p_id);
                 end;$$;
                 set local role authenticated;
                 set local request.jwt.claims=${quoteSql(JSON.stringify({sub: teacher, aal: "aal1", role: "authenticated"}))};
                 select course->'documents' from jsonb_array_elements(public.course_readiness()) course where course->>'id'='${run}';
                 rollback;`,
            );
            assert.deepEqual(JSON.parse(documents).map(({id}) => id), [roomDocument.id, document.id]);
            await sql(
                `update public.documents set deleted_at=now() where id='${document.id}'`,
            );
            assert.equal((await snap(run, teacher)).documents.length > 0, true);
            await sql(
                `update public.chat_members set removed_at=now() where room_id='${room}' and user_id='${teacher}'`,
            );
            assert.equal((await snap(run, teacher)).documents.length > 0, false);
        },
    );
    await check(
        "Preparation follows only still-allocated current intervals",
        async () => {
            const {run, claim} = await create();
            const original = (await snap(run)).prepared_days;
            const interval = await sql(
                `select id from public.assignment_sessions where claim_id='${claim}' order by starts_at limit 1`,
            );
            await sql(
                `update public.assignment_sessions set released_at=now() where id='${interval}'`,
            );
            assert.equal((await snap(run)).prepared_days.length, original.length - 1);
            await sql(
                `update public.assignment_sessions set released_at=null,ends_at=ends_at+interval '1 minute' where id='${interval}'`,
            );
            assert.equal((await snap(run)).prepared_days[0].prepared, false);
        },
    );
    await check(
        "Schedule confirmation is versioned and automatically invalidated by changed source intervals",
        async () => {
            const {run} = await create();
            const before = await snap(run);
            assert.equal(before.settings.sessions_confirmed, true);
            await sql(
                `update public.course_sessions set ends_at=ends_at+interval '1 minute' where course_run_id='${run}'`,
            );
            assert.equal((await snap(run)).settings.sessions_confirmed, false);
            await assert.rejects(confirm(run, before.settings.version - 1), /PT409/);
            await confirm(run);
            assert.equal((await snap(run)).settings.sessions_confirmed, false,
                "A schedule cannot pass the check while the teaching allocation has different times");
            await sql(`
              update public.job_sessions slot set ends_at = session.ends_at
                from public.course_sessions session where slot.course_session_id = session.id and session.course_run_id = '${run}';
              update public.assignment_sessions slot set ends_at = session.ends_at
                from public.course_sessions session where session.course_run_id = '${run}'
                and slot.starts_at = session.starts_at;
            `);
            await confirm(run);
            assert.equal((await snap(run)).settings.sessions_confirmed, true);
            assert.equal(testCheck(await snap(run), "access").complete, false,
                "A changed schedule needs a current access confirmation");
        },
    );
    await check(
        "Settings retries are idempotent while stale/concurrent decisions fail closed",
        async () => {
            const {run} = await create();
            const current = await snap(run),
                version = current.settings.version,
                key = randomUUID();
            const count = await sql(
                `select count(*) from private.course_readiness_events where course_run_id='${run}'`,
            );
            await Promise.all(
                Array.from({length: 4}, () => save(run, settings(), version, key)),
            );
            assert.equal((await snap(run)).settings.version, version + 1);
            assert.equal(
                Number(
                    await sql(
                        `select count(*) from private.course_readiness_events where course_run_id='${run}'`,
                    ),
                ),
                Number(count) + 1,
            );
            await assert.rejects(
                save(run, settings({instructions: "different"}), version, key),
                /retry conflict/,
            );
            const next = (await snap(run)).settings.version;
            const attempts = await Promise.allSettled([
                save(run, settings({instructions: "Choice one"}), next),
                save(run, settings({instructions: "Choice two"}), next),
            ]);
            assert.equal(attempts.filter((r) => r.status === "fulfilled").length, 1);
            const conflicts = attempts.filter((result) => result.status === "rejected");
            assert.equal(conflicts.length, 1);
            assert.match(conflicts[0].reason.message, /PT409/);
        },
    );
    await check(
        "Legacy acknowledgements remain versioned but cannot confirm today's preparation",
        async () => {
            const {run} = await create({prepared: false});
            await save(
                run,
                settings({
                    instructions_required: true,
                    instructions: "Fictional required safety instructions",
                }),
            );
            let state = await snap(run);
            assert.equal(testCheck(state, "instructions").complete, false);
            const version = state.settings.instruction_version,
                key = randomUUID();
            const ack = (who, v = version, k = key) =>
                receipt("acknowledge_course_instructions", actor(
                    who,
                    `select public.acknowledge_course_instructions('${run}',${v},'${k}')`,
                ));
            await assert.rejects(ack(peer), /42501/);
            await assert.rejects(ack(admin), /42501/);
            const first = await ack(teacher);
            assert.equal(await ack(teacher), first);
            assert.equal(await ack(teacher, version, randomUUID()), first);
            assert.equal(testCheck(await snap(run), "instructions").complete, false);
            await save(
                run,
                settings({
                    instructions_required: true,
                    instructions: "Fictional changed instructions",
                }),
            );
            await assert.rejects(ack(teacher, version, randomUUID()), /PT409/);
            assert.equal(testCheck(await snap(run), "instructions").complete, false);
            assert.equal(
                await sql(
                    `select count(*) from private.course_instruction_receipts where course_run_id='${run}'`,
                ),
                "1",
            );
        },
    );
    await check(
        "Tasks enforce assignee/management permission and retain correction history",
        async () => {
            const {run} = await create();
            const values = {
                title: "Fictional prepare material",
                responsible_user_id: teacher,
                required: true,
                due_at: null,
                archived: false,
            };
            const createTask = (who = admin, aal = "aal1") =>
                receipt("save_readiness_task", actor(
                    who,
                    `select public.save_readiness_task('${run}',null,${quoteSql(JSON.stringify(values))},0,'${randomUUID()}')`,
                    aal,
                ));
            await assert.rejects(createTask(teacher, "aal1"), /42501/);
            const task = await createTask(admin, "aal1");
            for (const taskId of ["null", quoteSql(task)]) {
                await assert.rejects(
                    actor(admin, `select public.save_readiness_task('${run}',${taskId},${quoteSql(JSON.stringify(values))},4,'${randomUUID()}')`),
                    /PT409/,
                );
            }
            let state = await snap(run);
            assert.equal(state.tasks[0].completed_at, null);
            const complete = (who, version, decision = true, key = randomUUID()) =>
                receipt("complete_readiness_task", actor(
                    who,
                    `select public.complete_readiness_task('${task}',${decision},${version},'${key}')`,
                ));
            await assert.rejects(complete(peer, 1), /42501/);
            await complete(teacher, 1);
            assert.ok((await snap(run)).tasks[0].completed_at);
            await assert.rejects(complete(teacher, 1), /PT409/);
            await complete(teacher, 2, false);
            assert.equal((await snap(run)).tasks[0].completed_at, null);
            assert.equal(
                await sql(
                    `select count(*) from private.course_readiness_events where course_run_id='${run}' and action='task_completed'`,
                ),
                "2",
            );
            state = await snap(run);
            const row = state.tasks[0];
            await actor(
                admin,
                `select public.save_readiness_task('${run}','${task}',${quoteSql(JSON.stringify({...values, archived: true}))},${row.version},'${randomUUID()}')`,
                "aal1",
            );
            assert.deepEqual((await snap(run)).tasks, []);
            assert.equal(
                await sql(
                    `select count(*) from private.course_readiness_tasks where id='${task}'`,
                ),
                "1",
            );
        },
    );
    await check(
        "Exact company sees only its operations and private contacts never leak",
        async () => {
            const {run, organisation} = await create();
            const state = await snap(run, teacher, "aal1");
            assert.equal(testCheck(state, "contact").complete, true);
            assert.ok(
                !JSON.stringify(state).includes("private-contact@example.invalid"),
            );
            assert.ok(!JSON.stringify(state).includes("restricted contact note"));
            await assert.rejects(snap(run, otherCustomer), /42501/);
            const changeMembership = (id, remove = false) => actor(
                admin,
                `select public.manage_client_organisation('${otherCustomer}','${id}',${remove})`,
                "aal1",
            );
            await changeMembership(organisation);
            const company = await snap(run, otherCustomer);
            assert.equal(company.company_preparation, true);
            assert.deepEqual(company.checks.map((item) => item.code), ["delivery", "contact"]);
            const contactHref = (id) => `/client?company=${id}#company-dispatch`;
            assert.equal(testCheck(company, "contact").href, contactHref(organisation));
            const [otherOrganisation, otherRun] = Array.from({length: 2}, randomUUID);
            await sql(`insert into public.organisations(id,name) values
                ('${otherOrganisation}','Fictional second readiness company');
                insert into public.course_runs(id,template_id,organisation_id,published)
                  select '${otherRun}',template_id,'${otherOrganisation}',true
                  from public.course_runs where id='${run}';`);
            await assert.rejects(snap(otherRun, otherCustomer), /42501/);
            await changeMembership(otherOrganisation);
            // Business memberships can coexist. Internal LMS access requires one active company.
            await assert.rejects(snap(run, otherCustomer), /42501/);
            await assert.rejects(snap(otherRun, otherCustomer), /42501/);
            await changeMembership(organisation, true);
            const otherContact = testCheck(await snap(otherRun, otherCustomer), "contact");
            assert.equal(otherContact.complete, false);
            assert.equal(otherContact.href, contactHref(otherOrganisation));
            await assert.rejects(snap(run, otherCustomer), /42501/);
            await changeMembership(otherOrganisation, true);
            await changeMembership(organisation);
            assert.equal(testCheck(await snap(run, otherCustomer), "contact").href, contactHref(organisation));
            assert.equal(company.teaching_outlines, undefined);
            for (const field of ["lecturers", "tasks", "jobs", "documents"]) {
                assert.deepEqual(company[field], []);
            }
            assert.equal(company.settings.instructions, "");
            assert.equal(company.meeting_url, "");
            assert.ok(!JSON.stringify(company).includes("private-contact@example.invalid"));
            await sql(
                `update public.organisation_contacts set archived_at=now() where organisation_id='${organisation}'`,
            );
            assert.equal(testCheck(await snap(run), "contact").complete, false);
            await sql(
                `update public.organisations set archived_at=now() where id='${organisation}'`,
            );
            await assert.rejects(snap(run, otherCustomer), /42501/);
        },
    );
    await check(
        "The current student paper or authored written exam completes the exam decision",
        async () => {
            const {run} = await create({prepared: false});
            const confirmNoExam = (v) => actor(teacher, `select public.confirm_course_without_exam('${run}',${v})`);
            const paper = await file(teacher, {kind: "material"});
            const link = randomUUID();
            await sql(`insert into private.course_exam_settings(run_id,required,version) values ('${run}',true,1);
                insert into private.course_exam_documents(id,run_id,version_id,audience,created_by)
                values ('${link}','${run}','${paper.version}','exam_staff','${teacher}')`);
            assert.equal((await snap(run)).exam_decision.state, "required");
            await sql(`update private.course_exam_documents set audience='students' where id='${link}'`);
            assert.equal((await snap(run)).exam_decision.state, "prepared");
            await sql(`update private.course_exam_documents set removed_at=now() where id='${link}'`);
            assert.equal((await snap(run)).exam_decision.state, "required");
            await sql(`update private.course_exam_settings set required=false,version=2 where run_id='${run}'`);
            assert.equal(await confirmNoExam(2), "3");
            await sql(`insert into private.course_text_exam_versions(run_id,revision,title,opens_at,closes_at,pass_percent,questions)
                values('${run}',1,'Fictional written exam',now()+interval '1 day',now()+interval '2 days',50,
                '[{"prompt":"Fictional question","max_points":10}]')`);
            assert.equal((await snap(run)).exam_decision.state, "prepared");
            await assert.rejects(confirmNoExam(3), /PT409/);
        },
    );
    await check(
        "A missing company contact is visible independently of legacy finance or exam requirements",
        async () => {
            const {run} = await create({
                requiresContract: false,
                topics: false,
                material: false,
                contact: false,
            });
            await save(run, settings({materials_required: true, agreement_required: true}));
            const state = await snap(run);
            assert.equal(testCheck(state, "contact").complete, false);
            assert.deepEqual(state.checks.filter((c) => c.applicable).map((c) => c.code),
                ["exam", "teaching_outline", "delivery", "instructions", "sessions", "contact", "access"]);
            assert.equal(testCheck(state, "exam").complete, true);
        },
    );
    await check(
        "Suspension immediately revokes preparation access and removes the inactive lecturer’s days",
        async () => {
            const {run} = await create();
            await actor(
                admin,
                `select public.set_user_active('${teacher}',false)`,
                "aal1",
            );
            await assert.rejects(snap(run, teacher, "aal1"), /42501/);
            assert.equal(testCheck(await snap(run), "instructions").applicable, false);
            await actor(
                admin,
                `select public.set_user_active('${teacher}',true)`,
                "aal1",
            );
        },
    );
    await check(
        "Cancellation removes preparation access and internal discovery remains offer-based",
        async () => {
            const {run, claim} = await create();
            await actor(
                teacher,
                `select public.cancel_job_assignment('${claim}','Fictional cancellation for replacement','${randomUUID()}')`,
            );
            await assert.rejects(snap(run, teacher, "aal1"), /42501/);
            assert.equal(testCheck(await snap(run), "instructions").applicable, false);
            assert.equal(
                await actor(
                    teacher,
                    `select count(*) from public.course_runs where id='${run}'`,
                ),
                "0",
                "An internal course run is private after its assignment ends",
            );
            assert.equal(
                await actor(
                    admin,
                    `select count(*) from public.course_runs where id='${run}'`,
                    "aal1",
                ),
                "1",
                "Management retains access to the course run",
            );
        },
    );
    await check(
        "No direct private ledger, anonymous function or percentage mutation bypass exists",
        async () => {
            const {run} = await create();
            await assert.rejects(
                save(run, {...settings(), percentage: 100}),
                /22023/,
            );
            for (const table of [
                "course_readiness_settings",
                "course_access_preparation",
                "course_teaching_outlines",
                "course_readiness_tasks",
                "course_instruction_receipts",
                "course_readiness_requests",
                "course_readiness_events",
                "course_exam_preparation",
            ]) {
                await assert.rejects(
                    actor(teacher, `select * from private.${table}`),
                    /42501/,
                );
                assert.equal(
                    await sql(
                        `select relrowsecurity from pg_class where oid='private.${table}'::regclass`,
                    ),
                    "t",
                );
            }
            await assert.rejects(
                sql(
                    "begin;set local role anon;select public.course_readiness();commit;",
                ),
                /42501/,
            );
            assert.match(
                await save(run, settings(), undefined, randomUUID(), admin, "aal1"),
                /^[a-f0-9-]{36}$/,
            );
            await assert.rejects(
                save(run, settings(), undefined, randomUUID(), peer, "aal1"),
                /42501/,
            );
        },
    );
    console.log(`\n${checks} course readiness PostgreSQL groups passed.`);
});
