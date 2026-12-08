/** Native PostgreSQL checks for signed lesson versions, current roles and tenant scope. */
import assert from "node:assert/strict";
import {randomUUID} from "node:crypto";
import {quoteSql as q, withTestDatabase} from "./testing/database.mjs";

await withTestDatabase("course_lesson_log", async ({actor, sql}) => {
    const [teacher, peer, admin, company, otherCompany] = Array.from({length: 5}, randomUUID);
    const [org, otherOrg, template, run, job, claim, first, second, future] = Array.from({length: 9}, randomUUID);
    const [start, end, secondStart, secondEnd] = [
        "2003-02-01T10:00:00Z", "2003-02-01T12:00:00Z",
        "2003-02-01T13:00:00Z", "2003-02-01T14:00:00Z",
    ];
    await sql(`
        insert into auth.users(id,email) values
          ${[teacher,peer,admin,company,otherCompany].map((id) => `(${q(id)},${q(id + "@example.invalid")})`).join(",")};
        update public.profiles set display_name = 'Fictional instructor' where id = ${q(teacher)};
        insert into public.user_roles(user_id,role) values
          (${q(teacher)},'lecturer'),(${q(peer)},'lecturer'),(${q(admin)},'admin'),
          (${q(company)},'client'),(${q(otherCompany)},'client');
        insert into public.organisations(id,name) values
          (${q(org)},'Fictional company'),(${q(otherOrg)},'Other fictional company');
        insert into public.client_organisation_memberships(user_id,organisation_id) values
          (${q(company)},${q(org)}),(${q(otherCompany)},${q(otherOrg)});
        insert into public.course_templates(id,title) values (${q(template)},'Fictional course');
        insert into public.course_runs(id,template_id,organisation_id) values
          (${q(run)},${q(template)},${q(org)});
        insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,location,
          amount,currency,rate_unit,total_amount,terms)
        values (${q(job)},${q(run)},'Fictional course','Fictional company','online','filled',
          'https://example.invalid/class',100,'EUR','fixed_total',100,'Fictional terms');
        insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,
          rate_unit,total_amount,terms,terms_version)
        values (${q(claim)},${q(job)},${q(teacher)},${q(randomUUID())},100,'EUR','fixed_total',
          100,'Fictional terms',1);
        insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at) values
          (${q(first)},${q(claim)},${q(teacher)},${q(start)},${q(end)}),
          (${q(second)},${q(claim)},${q(teacher)},${q(secondStart)},${q(secondEnd)}),
          (${q(future)},${q(claim)},${q(teacher)},'2090-02-01T10:00:00Z','2090-02-01T12:00:00Z');
    `);

    const rpc = async (user, name, args) =>
        JSON.parse(await actor(user, `select public.${name}(${args.join(",")})`));
    const list = (user, scope, ...rest) =>
        rpc(user, "course_lesson_log_list", [q(scope), ...rest]);
    const detail = (user, session = first) => rpc(user, "course_lesson_log_detail", [q(session)]);
    const sign = ({
        user = teacher, session = first, revision = 0, key = randomUUID(),
        reviewedStart = start, reviewedEnd = end, topic = "File permissions",
        description = "Demonstration and a paired exercise",
    } = {}) => rpc(user, "sign_course_lesson_log", [q(session), revision,
        q(reviewedStart), q(reviewedEnd), q(topic), q(description), q(key)]);

    await assert.rejects(actor(teacher, "select * from private.course_lesson_log_versions"), /42501/);
    assert.equal(await sql("select has_function_privilege('anon','public.course_lesson_log_detail(uuid)','execute')"), "f");
    const page = await list(teacher, "own", "null", "null", "1");
    assert.equal(page.items[0].session_id, second);
    assert.equal(page.has_more, true);
    assert.deepEqual((await list(teacher, "own", q(secondStart), q(second), "1")).items.map((item) => item.session_id), [first]);
    assert.deepEqual((await list(company, "customer")).items, []);
    assert.deepEqual((await list(admin, "management")).items, []);
    await assert.rejects(detail(company), /42501/);
    await assert.rejects(detail(peer), /42501/);
    await assert.rejects(sign({user: peer}), /42501/);
    await assert.rejects(sign({user: company}), /42501/);
    await assert.rejects(sign({session: future, reviewedStart: "2090-02-01T10:00:00Z", reviewedEnd: "2090-02-01T12:00:00Z"}), /22023/);
    await assert.rejects(sign({topic: "   "}), /22023/);
    await assert.rejects(sign({reviewedEnd: secondEnd}), /PT409/);
    console.log("PASS class-log ownership, ended sessions, same-day pagination and schedule version checks");

    const key = randomUUID();
    const firstSignature = await sign({key});
    assert.equal(firstSignature.revision, 1);
    assert.equal(firstSignature.lecturer_name, "Fictional instructor");
    assert.equal(Date.parse(firstSignature.scheduled_start), Date.parse(start));
    assert.deepEqual(await sign({key}), firstSignature);
    await assert.rejects(sign({key, description: "Different input"}), /22023/);
    await assert.rejects(sign(), /PT409/);
    await assert.rejects(sql("update private.course_lesson_log_versions set topic = 'changed'"), /55000/);
    await assert.rejects(sql("delete from private.course_lesson_log_versions"), /55000/);
    assert.equal((await detail(company)).signed.description, firstSignature.description);
    assert.equal((await detail(company)).can_sign, false);
    await assert.rejects(detail(otherCompany), /42501/);
    const correction = await sign({revision: 1, description: "Demonstration, exercise and feedback"});
    assert.equal(correction.revision, 2);
    assert.deepEqual((await detail(teacher)).history, [firstSignature]);
    assert.deepEqual((await detail(admin)).history, [firstSignature]);
    assert.deepEqual((await detail(company)).history, [firstSignature]);

    await rpc(company, "set_company_lecturer_block", [q(org), q(teacher), "true", "0"]);
    assert.equal((await detail(teacher)).can_sign, false);
    assert.deepEqual((await detail(teacher)).history, [firstSignature]);
    assert.deepEqual(await sign({key}), firstSignature);
    assert.deepEqual((await list(teacher, "own")).items.map((item) => item.session_id), [first]);
    assert.deepEqual((await detail(company)).history, [firstSignature]);
    await assert.rejects(sign({revision: 2}), /42501/);
    await rpc(company, "set_company_lecturer_block", [q(org), q(teacher), "false", "1"]);
    assert.equal((await detail(teacher)).can_sign, true);
    assert.equal(await sql("select count(*) from public.audit_events where action='course_lesson_log.signed'"), "2");
    assert.equal(await sql("select count(*) from private.delivery_submissions"), "0");
    await assert.rejects(actor(teacher, `select public.delivery_session(${q(first)})`), /42501/);
    await assert.rejects(actor(teacher, `select public.save_delivery_draft(${q(first)},0,'{}'::jsonb,${q(randomUUID())})`), /42501/);
    await assert.rejects(actor(teacher, `select public.submit_delivery(${q(first)},0,${q(randomUUID())})`), /42501/);
    assert.deepEqual(JSON.parse(await actor(teacher, "select public.delivery_sessions('own')")).items, []);
    assert.equal(await sql("select count(*) from private.delivery_records"), "0");
    console.log("PASS immutable revisions, input-bound retries, own-company sharing and retained-only evidence");

    // Signed revisions remain immutable regardless of which parent is selected.
    // The preview detects them before creating a destructive execution receipt.
    for (const [kind, target] of [
        ["course_run", run], ["assignment", claim], ["job", job],
        ["organisation", org], ["account", teacher],
    ]) {
        const plan = await rpc(admin, "deletion_preview", [q(kind), q(target)]);
        assert.equal(plan.can_confirm, false, kind);
        assert.equal(plan.counts["private.course_lesson_log_versions"] ?? 0, 0, kind);
        assert.ok(plan.blockers.some(({kind, count}) =>
            kind === "private.course_lesson_log_versions" && count === 2));
        await assert.rejects(rpc(admin, "deletion_confirm", [
            q(plan.plan_id), q(randomUUID()), q("DELETE"),
        ]), /23503/);
    }
    assert.equal(await sql("select count(*) from private.deletion_operations"), "0");
    assert.equal(await sql("select count(*) from private.course_lesson_log_versions"), "2");
    console.log("PASS signed lesson history blocks every affected deletion before confirmation");

    const extraRun = randomUUID(), extraJob = randomUUID(), extraClaim = randomUUID(), extraSession = randomUUID();
    await sql(`
        insert into public.course_runs(id,template_id,organisation_id)
          values (${q(extraRun)},${q(template)},${q(otherOrg)});
        insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,location,
          amount,currency,rate_unit,total_amount,terms)
        values (${q(extraJob)},${q(extraRun)},'Other fictional course','Other fictional company','online','filled',
          'https://example.invalid/class',100,'EUR','fixed_total',100,'Fictional terms');
        insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,
          rate_unit,total_amount,terms,terms_version)
        values (${q(extraClaim)},${q(extraJob)},${q(teacher)},${q(randomUUID())},100,'EUR','fixed_total',
          100,'Fictional terms',1);
        insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at) values
          (${q(extraSession)},${q(extraClaim)},${q(teacher)},'2003-02-02T10:00:00Z','2003-02-02T12:00:00Z');
    `);
    const exact = (user, scope, courseId, beforeAt = "null", beforeId = "null") =>
        list(user, scope, beforeAt, beforeId, "1", q(courseId));
    assert.equal((await list(teacher, "own", "null", "null", "1")).items[0].session_id, extraSession);
    assert.deepEqual((await exact(teacher, "own", run)).items.map((item) => item.session_id), [second]);
    assert.deepEqual((await exact(teacher, "own", run, q(secondStart), q(second))).items.map((item) => item.session_id), [first]);
    assert.deepEqual((await exact(peer, "own", run)).items, []);
    assert.deepEqual((await exact(admin, "management", run)).items.map((item) => item.session_id), [first]);
    assert.deepEqual((await exact(company, "customer", run)).items.map((item) => item.session_id), [first]);
    assert.deepEqual((await exact(otherCompany, "customer", run)).items, []);
    await assert.rejects(exact(company, "management", run), /42501/);
    console.log("PASS exact course filter runs before pagination and keeps lecturer, management and company scope");
    await sql(`update public.course_runs set organisation_id = ${q(otherOrg)} where id = ${q(run)}`);
    await assert.rejects(detail(company), /42501/);
    await assert.rejects(detail(otherCompany), /42501/);
    assert.deepEqual((await list(otherCompany, "customer")).items, []);
    await sql(`update public.course_runs set organisation_id = ${q(org)} where id = ${q(run)};
      update public.client_organisation_memberships set removed_at = clock_timestamp()
      where organisation_id = ${q(org)} and user_id = ${q(company)};
      update public.assignment_sessions set released_at = clock_timestamp() where id = ${q(first)};`);
    await assert.rejects(detail(company), /42501/);
    assert.equal((await detail(teacher)).can_sign, false);
    await assert.rejects(sign({revision: 2}), /42501/);
    assert.equal((await detail(teacher)).signed.revision, 2);
    console.log("PASS immediate reassignment/membership revocation and released-session history");
});
