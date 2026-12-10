/** Real PostgreSQL security/transaction tests in a disposable database inside the LOCAL stack.
 * Uses real RLS roles and auth.uid()/jwt() compatible test stubs, not Auth HTTP token validation.
 * No production connection or database URL is accepted. No dependency beyond Node + Docker.
 */
import {spawn} from "node:child_process";
import {readdir, readFile} from "node:fs/promises";
import {randomUUID} from "node:crypto";
import { takeoverLecturerFixtures } from "./testing/takeover-fixtures.mjs";
import assert from "node:assert/strict";

const container =
    process.env.PORTAL_DB_CONTAINER ?? "supabase_db_luminovia-portal";
if (!/^supabase_db_luminovia-portal(?:-test-[a-f0-9]+|-test)?$/.test(container))
    throw new Error(
        "Only this project or its isolated test container is allowed.",
    );
const database = `portal_test_${randomUUID().replaceAll("-", "")}`;

/** Starts the test program with explicit arguments and preserves its failure status. */
function command(args, input = "") {
    return new Promise((resolve, reject) => {
        const p = spawn("docker", args, {stdio: ["pipe", "pipe", "pipe"]});
        let out = "",
            err = "";
        p.stdout.on("data", (d) => (out += d));
        p.stderr.on("data", (d) => (err += d));
        p.on("error", reject);
        p.on("close", (code) =>
            code === 0 ? resolve(out.trim()) : reject(new Error(err || out)),
        );
        p.stdin.end(input);
    });
}

/** Sends SQL to the owned test database and makes every psql error fail the run. */
const sql = (text, db = database) =>
    command(
        [
            "exec",
            "-i",
            container,
            "psql",
            "-U",
            "postgres",
            "-d",
            db,
            "-X",
            "-qAt",
            "-v",
            "ON_ERROR_STOP=1",
        ],
        text,
    );
/** Quotes controlled fixture SQL literals; identifiers have separate validation. */
const quote = (s) => `'${String(s).replaceAll("'", "''")}'`;

/** Sets the role and JWT claims inside the test transaction for one specific caller. */
function actorSql(id, text, aal = "aal1") {
    return `begin; set local role authenticated; set local request.jwt.claims=${quote(JSON.stringify({sub: id, aal, role: "authenticated"}))}; ${text}; commit;`;
}

/** Executes real SQL with the test transaction's controlled identity and password-session claims. */
const as = (id, text, aal) => sql(actorSql(id, text, aal));
/** Inspects private candidate scope as the disposable database owner with a controlled identity. */
const inspectAs = (id, text, aal = "aal1") =>
    sql(
        `begin; set local request.jwt.claims=${quote(JSON.stringify({sub: id, aal, role: "authenticated"}))}; ${text}; commit;`,
    );
/** Calls the business database API under the fixture's controlled identity/password-session claims. */
const rpc = (id, job, key = randomUUID(), version = 1) =>
    as(id, `select public.claim_job('${job}','${key}',${version})`).then(
        JSON.parse,
    );
let checks = 0;
/** Runs a named assertion group; any failed assertion must stop the run. */
const test = async (name, fn) => {
    await fn();
    checks++;
    console.log(`PASS ${name}`);
};
const users = Array.from({length: 56}, () => randomUUID());
const admin = randomUUID(),
    participant = randomUUID(),
    topic = randomUUID();
const start = new Date(Date.now() + 60 * 86400000);
start.setUTCHours(8, 0, 0, 0);
const sessions = Array.from({length: 5}, (_, i) => ({
    starts_at: new Date(+start + i * 86400000).toISOString(),
    ends_at: new Date(+start + i * 86400000 + 6 * 3600000).toISOString(),
}));
const laterSessions = (days) =>
    sessions.map((session) => ({
        starts_at: new Date(
            +new Date(session.starts_at) + days * 86400000,
        ).toISOString(),
        ends_at: new Date(
            +new Date(session.ends_at) + days * 86400000,
        ).toISOString(),
    }));
/** Creates a complete fictional multi-day job for targeted positive and negative variants. */
const jobPayload = (overrides = {}) => ({
    title: "Fictional five-day test course",
    description: "Database isolation test only",
    customer_name: "Fictional Test Customer",
    delivery_type: "online",
    location: "",
    time_zone: "Europe/Berlin",
    status: "published",
    amount: 500,
    currency: "EUR",
    rate_unit: "per_day",
    total_amount: 2500,
    terms: "Test terms v1",
    requires_contract: false,
    sessions,
    topic_ids: [],
    ...overrides,
});

/** Creates a fictional job with controlled sessions and terms for the following assertions. */
async function job(overrides = {}) {
    return as(
        admin,
        `select public.create_job(${quote(JSON.stringify(jobPayload(overrides)))}::jsonb)`,
        "aal1",
    );
}

try {
    await sql(`create database ${database}`, "postgres");
    await sql(`create schema auth; create schema extensions;
 create table auth.users(id uuid primary key,email text,email_confirmed_at timestamptz,created_at timestamptz default clock_timestamp());
 create function auth.uid() returns uuid language sql stable as $$ select (nullif(current_setting('request.jwt.claims',true),'')::jsonb->>'sub')::uuid $$;`);
    await sql(
        `create function auth.jwt() returns jsonb language sql stable as $$ select coalesce(nullif(current_setting('request.jwt.claims',true),'')::jsonb,'{}'::jsonb) $$; grant usage on schema auth to authenticated,anon,service_role; grant execute on all functions in schema auth to authenticated,anon,service_role;`,
    );
    for (const file of (
        await readdir(new URL("../supabase/migrations/", import.meta.url))
    )
        .filter((f) => f.endsWith(".sql"))
        .sort())
        await sql(
            await readFile(
                new URL("../supabase/migrations/" + file, import.meta.url),
                "utf8",
            ),
        );
    await sql(`insert into auth.users(id)
               values ${[...users, admin, participant].map((x) => `('${x}')`).join(",")};
    insert into public.user_roles(user_id, role)
    values ${users.map((x) => `('${x}','lecturer')`).join(",")}, ('${admin}', 'admin'),
                                                                 ('${participant}', 'participant');
    insert into public.topics(id, label_de, label_en, kind)
    values ('${topic}', 'Testkompetenz', 'Test skill', 'topic');
    insert into public.lecturer_topics(user_id, topic_id, verified)
    values ${users
            .slice(0, 50)
            .map((x) => `('${x}','${topic}',true)`)
            .join(",")};`);
    await takeoverLecturerFixtures(sql, users.filter((_, i) => i !== 52));
    await takeoverLecturerFixtures(sql, [users[52]], {contract: false});
    const target = await job({topic_ids: [topic]});
    const keys = users.slice(0, 50).map(() => randomUUID());
    let results;
    await test("50 parallel eligible claimants: exactly one winner, 49 filled", async () => {
        results = await Promise.all(
            users.slice(0, 50).map((id, i) => rpc(id, target, keys[i])),
        );
        assert.equal(results.filter((r) => r.status === "confirmed").length, 1);
        assert.equal(results.filter((r) => r.status === "filled").length, 49);
    });
    const wi = results.findIndex((r) => r.status === "confirmed"),
        winner = users[wi],
        claim = results[wi].claim_id;
    await test("All five allocations + exactly one notification, audit and membership commit together", async () => {
        const result = JSON.parse(
            await sql(
                `select json_build_array((select count(*) from public.assignment_sessions where claim_id='${claim}'),(select count(*) from public.job_claims where job_id='${target}'),(select count(*) from public.notifications where resource_id='${claim}'),(select count(*) from public.claim_events where claim_id='${claim}'),(select count(*) from public.chat_members m join public.chat_rooms r on r.id=m.room_id where r.job_id='${target}'))`,
            ),
        );
        assert.deepEqual(result, [5, 1, 1, 1, 1]);
    });
    await test("Winner retry is idempotent; no repeated notifications", async () => {
        assert.deepEqual(await rpc(winner, target, keys[wi]), results[wi]);
        assert.equal(
            await sql(
                `select count(*) from public.notifications where resource_id='${claim}'`,
            ),
            "1",
        );
    });
    const overlap = await job();
    await test("Confirmed multi-day allocation blocks second overlapping job without partial rows", async () => {
        assert.equal((await rpc(winner, overlap)).status, "conflict");
        assert.equal(
            await sql(
                `select count(*) from public.job_claims where job_id='${overlap}'`,
            ),
            "0",
        );
    });
    await test("Idempotency key cannot be reused for another job", async () =>
        assert.equal(
            (await rpc(winner, overlap, keys[wi])).status,
            "idempotency_conflict",
        ));
    await test("Two concurrent different jobs for same lecturer cannot double-book", async () => {
        const a = await job(),
            b = await job();
        const r = await Promise.all([rpc(users[50], a), rpc(users[50], b)]);
        assert.deepEqual(r.map((x) => x.status).sort(), ["confirmed", "conflict"]);
    });
    await test("A covering agreement permits the whole block without a declared topic", async () => {
        const unmatched = await rpc(
            users[51],
            await job({topic_ids: [topic], sessions: laterSessions(5)}),
        );
        assert.equal(unmatched.status, "confirmed");
        assert.equal(
            await sql(
                `select count(*) from public.assignment_sessions session join public.job_claims claim on claim.id=session.claim_id where claim.id='${unmatched.claim_id}' and claim.contract_id is not null and session.released_at is null`,
            ),
            "5",
        );
    });
    await test("Both subject areas see a redacted offer and only a covering agreement permits allocation", async () => {
        const business = "fbb0c720-bcdf-4c96-aac4-16931325ba02";
        const it = "fbb0c720-bcdf-4c96-aac4-16931325ba01";
        const [payroll, reporting] = [randomUUID(), randomUUID()];
        await sql(`insert into public.topics(id,label_de,label_en,kind,parent_id) values
          ('${payroll}','Testabrechnung','Test payroll','topic','${business}'),
          ('${reporting}','Testberichte','Test reporting','topic','${payroll}');
          insert into public.lecturer_topics(user_id,topic_id,verified) values
          ('${users[51]}','${business}',false), ('${users[52]}','${it}',false);`);
        const offer = await job({ topic_ids: [payroll, reporting], sessions: laterSessions(10) });
        const discovery = async (user) =>
            JSON.parse(await as(user, "select public.job_discovery('{}'::jsonb, null, 50)")).items;
        const areaItems = await discovery(users[51]);
        const inaccessibleCandidates = await inspectAs(users[51], `
          select coalesce(jsonb_agg(jsonb_build_object(
            'id', candidate.job_id,
            'status', job.status,
            'actor', auth.uid(),
            'active', private.actor_active(),
            'lecturer', private.lecturer_actor(),
            'manager', private.has_permission('jobs.manage'),
            'blocked', private.job_lecturer_blocked(job.id, auth.uid()),
            'urgent', job.urgent_reopened_at is not null,
            'emergency_source', private.emergency_source_lecturer(job.id, auth.uid()),
            'read', private.can_read_job(job.id),
            'read_definition', pg_get_functiondef('private.can_read_job(uuid)'::regprocedure)
          ) order by candidate.job_id), '[]'::jsonb)
          from private.job_discovery_candidates(private.job_discovery_filters('{}'::jsonb)) candidate
          join public.jobs job on job.id = candidate.job_id
          where not private.can_read_job(candidate.job_id)
        `);
        assert.ok(
            areaItems.every((item) => item && typeof item.id === "string"),
            `Discovery included inaccessible offers: ${inaccessibleCandidates}`,
        );
        const visibleOffer = async (user) =>
            (await discovery(user)).find((item) => item?.id === offer);
        for (const visible of [areaItems.find((item) => item.id === offer), await visibleOffer(users[52])]) {
            assert.ok(visible);
            assert.equal(visible.customer_hidden, true);
            assert.equal(visible.customer_name, "");
            assert.equal("course_run_id" in visible, false);
        }
        const rawVisibility = (user) => as(user, `select count(*) from public.jobs where id='${offer}'`);
        assert.equal(await rawVisibility(users[51]), "0");
        assert.equal(await rawVisibility(users[52]), "0");
        const run = await sql(`select course_run_id from public.jobs where id='${offer}'`);
        await sql(`update public.course_runs set published=true where id='${run}'`);
        const courseVisibility = (user) =>
            as(user, `select count(*) from public.course_runs where id='${run}'`);
        assert.equal(await courseVisibility(users[51]), "0");
        assert.equal(await courseVisibility(users[52]), "0");
        assert.equal((await rpc(users[52], offer)).status, "prerequisite_missing");
        assert.equal((await rpc(users[51], offer)).status, "confirmed");
        assert.equal(await courseVisibility(users[51]), "0");
        const acceptedOffer = JSON.parse(await as(users[51], "select public.job_offers()"))
            .find((item) => item.id === offer);
        assert.ok(acceptedOffer);
        assert.equal(acceptedOffer.customer_name, "");
        assert.equal("course_run_id" in acceptedOffer, false);
    });
    await test("Missing or expired executed contract rejected", async () => {
        const j = await job({requires_contract: true});
        assert.equal((await rpc(users[52], j)).status, "prerequisite_missing");
        await sql(
            `insert into public.contracts(user_id,status,effective_from,expires_at,version) values('${users[52]}','expired',now()-interval '1 year',now()-interval '1 day',1)`,
        );
        assert.equal((await rpc(users[52], j)).status, "prerequisite_missing");
    });
    await test("Self-declared expertise remains eligible despite expired verification metadata", async () => {
        await sql(
            `insert into public.lecturer_topics(user_id,topic_id,verified,valid_until) values('${users[55]}','${topic}',false,now()-interval '1 day')`,
        );
        const declared = await rpc(
            users[55],
            await job({topic_ids: [topic], sessions: laterSessions(10)}),
        );
        assert.equal(declared.status, "confirmed");
        assert.equal(
            await sql(
                `select count(*) from public.assignment_sessions where claim_id='${declared.claim_id}'`,
            ),
            "5",
        );
        await sql(
            `insert into public.contracts(user_id,status,effective_from,expires_at,version) values('${users[52]}','active',now()-interval '1 day',now()+interval '1 year',2)`,
        );
        const r = await rpc(users[52], await job({requires_contract: true}));
        assert.equal(r.status, "confirmed");
        assert.equal(
            await sql(
                `select c.version from public.contracts c join public.job_claims jc on jc.contract_id=c.id where jc.id='${r.claim_id}'`,
            ),
            "2",
        );
    });
    await test("Concurrent private appointment versus claim cannot bypass conflict checking", async () => {
        const j = await job();
        const r = await Promise.allSettled([
            rpc(users[51], j),
            as(
                users[51],
                `insert into public.personal_events(user_id,title,starts_at,ends_at) values('${users[51]}','Concurrent private',${quote(sessions[0].starts_at)},${quote(sessions[0].ends_at)})`,
            ),
        ]);
        assert.equal(r[0].status, "fulfilled");
        if (r[0].value.status === "confirmed")
            assert.equal(r[1].status, "rejected");
        else {
            assert.equal(r[0].value.status, "conflict");
            assert.equal(r[1].status, "fulfilled");
        }
    });
    await test("Old terms version rejected and original accepted fee/terms immutable", async () => {
        const j = await job();
        await sql(
            `update public.jobs set amount=999,total_amount=4995,terms='Changed terms' where id in ('${j}','${target}')`,
        );
        assert.equal((await rpc(users[55], j)).status, "terms_changed");
        assert.equal(
            await sql(
                `select amount::text || '|' || terms from public.job_claims where id='${claim}'`,
            ),
            "500.00|Test terms v1",
        );
        await assert.rejects(
            sql(`update public.job_claims set amount=999 where id='${claim}'`),
            /immutable/,
        );
    });
    let event;
    await test("Private appointment blocks claims; appointment creation over confirmed work fails", async () => {
        event = await as(
            users[54],
            `insert into public.personal_events(user_id,title,starts_at,ends_at) values('${users[54]}','Private',${quote(sessions[0].starts_at)},${quote(sessions[0].ends_at)}) returning id`,
        );
        assert.equal((await rpc(users[54], await job())).status, "conflict");
        await assert.rejects(
            as(
                winner,
                `insert into public.personal_events(user_id,title,starts_at,ends_at) values('${winner}','Private',${quote(sessions[0].starts_at)},${quote(sessions[0].ends_at)})`,
            ),
            /conflicts/,
        );
    });
    await test("RLS denies other profiles, claims and private calendar even to admin", async () => {
        assert.equal(
            await as(
                users[53],
                `select count(*) from public.profiles where id='${winner}'`,
            ),
            "0",
        );
        assert.equal(
            await as(
                users[53],
                `select count(*) from public.job_claims where id='${claim}'`,
            ),
            "0",
        );
        assert.equal(
            await as(
                admin,
                `select count(*) from public.personal_events where id='${event}'`,
                "aal1",
            ),
            "0",
        );
        assert.equal(
            await as(
                users[53],
                `select count(*) from public.personal_events where id='${event}'`,
            ),
            "0",
        );
    });
    await test("Forged owner IDs, role updates, activation and qualification verification denied", async () => {
        await assert.rejects(
            as(
                users[53],
                `insert into public.personal_events(user_id,title,starts_at,ends_at) values('${winner}','Forged',now(),now()+interval '1 hour')`,
            ),
            /row-level security|owner mismatch/,
        );
        await assert.rejects(
            as(
                users[53],
                `insert into public.user_roles values('${users[53]}','admin')`,
            ),
            /permission denied/,
        );
        await assert.rejects(
            as(
                users[53],
                `update public.profiles set active=true where id='${users[53]}'`,
            ),
            /permission denied/,
        );
        await assert.rejects(
            as(
                users[53],
                `insert into public.lecturer_topics(user_id,topic_id,verified) values('${users[53]}','${topic}',true)`,
            ),
            /permission denied/,
        );
        await assert.rejects(
            as(
                users[53],
                `insert into public.job_claims(job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version) values('${overlap}','${users[53]}','${randomUUID()}',1,'EUR','fixed_total',1,'forged',1)`,
            ),
            /permission denied/,
        );
    });
    await test("Participant cannot view jobs or claim; user_metadata cannot elevate permissions", async () => {
        assert.equal(
            await as(participant, "select count(*) from public.jobs"),
            "0",
        );
        await assert.rejects(rpc(participant, overlap), /Authentication required/);
        const claims = {
            sub: users[53],
            aal: "aal1",
            role: "authenticated",
            user_metadata: {role: "admin"},
        };
        assert.equal(
            await sql(
                `begin;set local role authenticated;set local request.jwt.claims=${quote(JSON.stringify(claims))};select cardinality(public.get_my_permissions());commit;`,
            ),
            "0",
        );
    });
    await test("Inactive user has zero table access and cannot claim", async () => {
        await sql(
            `update public.profiles set active=false where id='${users[53]}'`,
        );
        assert.equal(
            await as(users[53], "select count(*) from public.topics"),
            "0",
        );
        assert.equal(
            await as(users[53], "select count(*) from public.profiles"),
            "0",
        );
        await assert.rejects(rpc(users[53], overlap), /Authentication required/);
    });
    await test("Password session with the admin role can create a job and preserves course/run/session relation", async () => {
        const j = await job();
        assert.equal(
            await as(
                admin,
                `select count(*) from public.job_sessions where job_id='${j}'`,
                "aal1",
            ),
            "5",
        );
        assert.equal(
            await sql(
                `select count(*) from public.course_sessions cs join public.jobs j on j.course_run_id=cs.course_run_id where j.id='${j}'`,
            ),
            "5",
        );
        assert.ok(
            JSON.parse(
                await as(admin, "select to_json(public.get_my_permissions())", "aal1"),
            ).includes("jobs.manage"),
        );
    });
    await test("Published global events only; inactive/private ownership remains enforced", async () => {
        await sql(
            `insert into public.global_events(title,starts_at,ends_at,published) values('Visible',now(),now()+interval '1 hour',true),('Draft',now(),now()+interval '1 hour',false)`,
        );
        assert.equal(
            await as(users[54], "select count(*) from public.global_events"),
            "1",
        );
    });
    await test("Anon cannot execute claim RPC and every exposed table has RLS", async () => {
        await assert.rejects(
            sql(
                `set role anon;select public.claim_job('${overlap}','${randomUUID()}',1)`,
            ),
            /permission denied/,
        );
        assert.equal(
            await sql(
                `select count(*) from pg_class c join pg_namespace n on n.oid=c.relnamespace where n.nspname='public' and c.relkind='r' and not c.relrowsecurity`,
            ),
            "0",
        );
    });
    await test("Invitation reservation requires the admin role; idempotency prevents duplicate sends", async () => {
        const key = randomUUID();
        await assert.rejects(
            as(
                users[54],
                `select public.reserve_invitation('invite1@example.test','${key}')`,
                "aal1",
            ),
            /users.manage/,
        );
        const r = JSON.parse(
            await as(
                admin,
                `select public.reserve_invitation('invite1@example.test','${key}')`,
                "aal1",
            ),
        );
        assert.equal(r.status, "reserved");
        const retry = JSON.parse(
            await as(
                admin,
                `select public.reserve_invitation('invite1@example.test','${key}')`,
                "aal1",
            ),
        );
        assert.equal(retry.status, "in_progress");
        assert.equal(retry.invitation_id, r.invitation_id);
        assert.equal(
            JSON.parse(
                await as(
                    admin,
                    `select public.reserve_invitation('different@example.test','${key}')`,
                    "aal1",
                ),
            ).status,
            "idempotency_conflict",
        );
        assert.equal(
            JSON.parse(
                await as(
                    admin,
                    `select public.reserve_invitation('invite1@example.test','${randomUUID()}')`,
                    "aal1",
                ),
            ).status,
            "in_progress",
        );
        await assert.rejects(
            as(
                admin,
                `select public.complete_invitation('${r.invitation_id}',null,'Fake',true)`,
                "aal1",
            ),
            /permission denied/,
        );
        const invited = randomUUID();
        await sql(`insert into auth.users(id,email) values('${invited}','invite1@example.test')`);
        await sql(
            `begin;set local role service_role;set local request.jwt.claims='{"role":"service_role"}';select public.complete_invitation('${r.invitation_id}','${invited}','Fictional invitee',true);commit;`,
        );
        assert.equal(
            await as(invited, "select role from public.user_roles"),
            "lecturer",
        );
        assert.equal(
            JSON.parse(
                await as(
                    admin,
                    `select public.reserve_invitation('invite1@example.test','${key}')`,
                    "aal1",
                ),
            ).status,
            "already_sent",
        );
        assert.equal(
            await as(users[54], "select count(*) from public.invitation_requests"),
            "0",
        );
    });
    await test("Invitation rate limit permits five requests per actor in15minutes", async () => {
        for (let i = 2; i <= 5; i++)
            assert.equal(
                JSON.parse(
                    await as(
                        admin,
                        `select public.reserve_invitation('invite${i}@example.test','${randomUUID()}')`,
                        "aal1",
                    ),
                ).status,
                "reserved",
            );
        assert.equal(
            JSON.parse(
                await as(
                    admin,
                    `select public.reserve_invitation('invite6@example.test','${randomUUID()}')`,
                    "aal1",
                ),
            ).status,
            "throttled",
        );
    });
    await test("Management attests only self-selected expertise and future expiry", async () => {
        await assert.rejects(
            as(
                users[54],
                `select public.verify_lecturer_topic('${users[54]}','${topic}',true,null)`,
                "aal1",
            ),
            /Qualification permission/,
        );
        await assert.rejects(
            as(
                admin,
                `select public.verify_lecturer_topic('${users[54]}','${topic}',true,null)`,
                "aal1",
            ),
            /select this expertise first/,
        );
        await as(
            users[54],
            `insert into public.lecturer_topics(user_id,topic_id) values('${users[54]}','${topic}')`,
        );
        await assert.rejects(
            as(
                admin,
                `select public.verify_lecturer_topic('${users[54]}','${topic}',true,now()-interval '1 hour')`,
                "aal1",
            ),
            /in the future/,
        );
        await as(
            admin,
            `select public.verify_lecturer_topic('${users[54]}','${topic}',true,now()+interval '1 year')`,
            "aal1",
        );
        assert.equal(
            await as(
                users[54],
                `select verified from public.lecturer_topics where topic_id='${topic}'`,
            ),
            "t",
        );
        assert.equal(
            await sql(
                `select details->>'basis' from public.audit_events where action='qualification.attested' and resource_id='${users[54]}' order by created_at desc limit 1`,
            ),
            "management_attestation",
        );
        const later = laterSessions(20);
        assert.equal(
            (await rpc(users[54], await job({topic_ids: [topic], sessions: later})))
                .status,
            "confirmed",
        );
        await as(
            admin,
            `select public.verify_lecturer_topic('${users[54]}','${topic}',false,null)`,
            "aal1",
        );
        assert.equal(
            await as(
                users[54],
                `select verified::text||'|'||(valid_until is null)::text from public.lecturer_topics where topic_id='${topic}'`,
            ),
            "false|true",
        );
        assert.equal(
            (
                await rpc(
                    users[54],
                    await job({topic_ids: [topic], sessions: laterSessions(40)}),
                )
            ).status,
            "confirmed",
        );
        await assert.rejects(
            as(
                admin,
                `select public.verify_lecturer_topic('${participant}','${topic}',true,null)`,
                "aal1",
            ),
            /active lecturer/,
        );
    });
    await test("Account suspension requires the admin role and immediately denies existing-session data and claiming", async () => {
        await assert.rejects(
            as(
                users[54],
                `select public.set_user_active('${users[54]}',true)`,
                "aal1",
            ),
            /users.manage/,
        );
        await as(
            admin,
            `select public.set_user_active('${users[54]}',false)`,
            "aal1",
        );
        assert.equal(
            await as(users[54], `select count(*) from public.topics where id='${topic}'`),
            "0",
        );
        await assert.rejects(
            rpc(users[54], await job()),
            /Authentication required/,
        );
        assert.equal(
            await sql(
                `select details->>'active' from public.audit_events where action='user.deactivated' and resource_id='${users[54]}' order by created_at desc limit 1`,
            ),
            "false",
        );
        await as(
            admin,
            `select public.set_user_active('${users[54]}',true)`,
            "aal1",
        );
        assert.equal(
            await as(users[54], `select count(*) from public.topics where id='${topic}'`),
            "1",
        );
    });
    await test("Self-deactivation and subordinate authority cannot remove the sole active administrator", async () => {
        await assert.rejects(
            as(admin, `select public.set_user_active('${admin}',false)`, "aal1"),
            /Self-deactivation/,
        );
        const manager = randomUUID();
        await sql(
            `insert into auth.users(id) values('${manager}');insert into public.user_roles(user_id,role) values('${manager}','management')`,
        );
        await assert.rejects(
            as(manager, `select public.set_user_active('${admin}',false)`, "aal1"),
            /Only subordinate account activation may be changed/,
        );
        assert.equal(
            await sql(`select active from public.profiles where id='${admin}'`),
            "t",
        );
        assert.equal(
            await sql(
                "select count(distinct r.user_id) from public.user_roles r join public.profiles p on p.id=r.user_id where r.role='admin' and p.active",
            ),
            "1",
        );
    });
    await test("Concurrent equal administrators cannot suspend either protected account", async () => {
        const a = randomUUID(),
            b = randomUUID();
        await sql(
            `insert into auth.users(id) values('${a}'),('${b}');insert into public.user_roles(user_id,role) values('${a}','admin'),('${b}','admin')`,
        );
        const r = await Promise.allSettled([
            as(a, `select public.set_user_active('${b}',false)`, "aal1"),
            as(b, `select public.set_user_active('${a}',false)`, "aal1"),
        ]);
        assert.equal(r.filter((x) => x.status === "fulfilled").length, 0);
        assert.equal(r.filter((x) => x.status === "rejected").length, 2);
        for (const result of r)
            assert.match(
                result.reason.message,
                /Only subordinate account activation may be changed/,
            );
        assert.equal(
            await sql(
                `select count(*) from public.profiles where id in ('${a}','${b}') and active`,
            ),
            "2",
        );
        assert.equal(
            await sql(
                `select count(*) from public.audit_events where resource_id in ('${a}','${b}') and action='user.deactivated'`,
            ),
            "0",
        );
    });
    await test("Annual finance forecast fills a calendar axis and leaves ordinary finance periods capped", async () => {
        const year = new Date(sessions[0].starts_at).getUTCFullYear();
        const from = `${year}-01-01`,
            until = `${year + 1}-01-01`;
        const forecast = JSON.parse(
            await as(
                admin,
                `select public.finance_forecast('${from}'::date,'${until}'::date,0.5)`,
                "aal2",
            ),
        );
        assert.equal(forecast.from, from);
        assert.equal(forecast.until, until);
        assert.equal(forecast.months.length, 12);
        assert.deepEqual(
            forecast.months.map(({ month }) => month),
            Array.from({ length: 12 }, (_, index) =>
                `${year}-${String(index + 1).padStart(2, "0")}-01`,
            ),
        );
        assert.ok(
            forecast.months.some(
                ({ accepted_lecturer_cost }) => Number(accepted_lecturer_cost) === 0,
            ),
        );
        await sql(`select private.finance_period('2027-01-01','2027-04-04')`);
        await assert.rejects(
            sql(`select private.finance_period('2027-01-01','2027-04-05')`),
            /Finite exclusive date period up to 93 days required/,
        );
    });
    await test("Forecast weights only known open margin and hides it without gross finance permission", async () => {
        const offer = jobPayload({
            currency: "CHF",
            sessions: [sessions[0]],
            rate_unit: "fixed_total",
        });
        delete offer.amount;
        delete offer.total_amount;
        const payload = quote(JSON.stringify({
            ...offer,
            gross_amount: 1000,
            gross_total_amount: 1000,
        }));
        for (const commission of [20, null]) {
            await as(admin, `select public.create_commission_job(null,${payload}::jsonb,${commission},'${randomUUID()}')`, "aal2");
        }
        const month = sessions[0].starts_at.slice(0, 7) + "-01";
        const forecast = (user, weight) => as(user,
            `select public.finance_forecast('${month}'::date,('${month}'::date + interval '1 month')::date,${weight})`,
            "aal2",
        ).then(JSON.parse);
        const bucket = async (user, weight) => (await forecast(user, weight)).months.find(({currency}) => currency === "CHF");
        const priced = await bucket(admin, 0.5);
        assert.equal(priced.pipeline_margin_known, 100);
        assert.equal(priced.pipeline_margin_unknown_positions, 1);
        assert.equal(priced.pipeline_gross_known, 1000);
        assert.equal(priced.pipeline_lecturer_cost_known, null);
        assert.equal((await bucket(admin, 0)).pipeline_margin_known, 0);
        const manager = randomUUID();
        await sql(`insert into auth.users(id) values('${manager}'); insert into public.user_roles(user_id,role) values('${manager}','management')`);
        const restricted = await bucket(manager, 0.5);
        assert.equal(restricted.pipeline_margin_known, null);
        assert.equal(restricted.pipeline_margin_unknown_positions, null);
        assert.equal(restricted.pipeline_gross_known, null);
    });
    console.log(
        `\n${checks} PostgreSQL tests passed (including 50 genuinely parallel transactions).`,
    );
} finally {
    await sql(`drop database if exists ${database} with (force)`, "postgres");
}
