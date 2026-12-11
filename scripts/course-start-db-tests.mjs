/** Verify course-start requirements, versioned responsibility and alert routing in isolated PostgreSQL. */
import assert from "node:assert/strict";
import {randomUUID} from "node:crypto";
import {quoteSql as q, withTestDatabase} from "./testing/database.mjs";

await withTestDatabase("course_start", async ({sql, actor}) => {
    const [owner, backup, outsider, course, template] = Array.from({length: 5}, randomUUID);
    await sql(`insert into auth.users(id,email) values
      (${q(owner)},'owner@example.invalid'),(${q(backup)},'backup@example.invalid'),
      (${q(outsider)},'outsider@example.invalid');
      insert into public.user_roles(user_id,role) values
      (${q(owner)},'admin'),(${q(backup)},'management'),(${q(outsider)},'lecturer');
      insert into public.course_templates(id,title) values (${q(template)},'Fictional start');
      insert into public.course_runs(id,template_id,published) values (${q(course)},${q(template)},true);
      insert into public.course_sessions(course_run_id,starts_at,ends_at) values
      (${q(course)},now()+interval '36 hours',now()+interval '38 hours');`);
    async function plan(who, run = course) {
        return JSON.parse(await actor(who, `select public.course_start_planning(${run ? q(run) : "null"})`));
    }
    function save(who, responsible, delegate, version) {
        return actor(who, `select public.set_course_start_responsibility(
          ${q(course)},${q(responsible)},${q(delegate)},${version})`);
    }
    const pending = (await plan(owner, null)).items[0];
    assert.equal(pending.status, "pending");
    assert.equal(pending.version, 0);
    assert.deepEqual(pending.missing, ["exam", "delivery", "sessions"]);
    await assert.rejects(plan(outsider), /42501/);
    // Staff can record an explicit no-exam decision before a lecturer is assigned.
    const confirmNoExam = (who) =>
        actor(who, `select public.confirm_course_without_exam(${q(course)},0)`);
    await assert.rejects(confirmNoExam(outsider), /42501/);
    assert.equal(await confirmNoExam(owner), "1");
    const withoutExam = (await plan(owner)).items[0];
    assert.equal(withoutExam.status, "pending");
    assert.deepEqual(withoutExam.missing, ["delivery", "sessions"]);
    await assert.rejects(save(outsider, owner, backup, 0), /42501/);
    await assert.rejects(save(owner, outsider, backup, 0), /22023/);
    assert.equal(await save(owner, owner, backup, 0), "1");
    assert.equal(await save(owner, owner, backup, 0), "1");
    await assert.rejects(save(owner, backup, owner, 0), /40001/);
    assert.equal((await plan(backup)).items[0].responsible_id, owner);
    assert.equal(await sql("select private.send_course_start_alerts()"), "1");
    assert.equal(await sql("select private.send_course_start_alerts()"), "0");
    assert.equal(await sql(`select user_id from public.notifications where kind='course_start_due'`), owner);

    await sql(`update public.course_sessions set starts_at=now()+interval '20 hours',
      ends_at=now()+interval '22 hours' where course_run_id=${q(course)}`);
    assert.equal((await plan(owner)).items[0].status, "overdue");
    assert.equal(await sql("select private.send_course_start_alerts()"), "1");
    assert.equal(await sql("select private.send_course_start_alerts()"), "0");
    const notice = await sql(`select resource_id from public.notifications
      where kind='course_start_escalated' and user_id=${q(backup)}`);
    assert.ok(notice);
    const inbox = JSON.parse(await actor(backup, "select public.notification_inbox()"));
    assert.ok(JSON.stringify(inbox).includes("/readiness/" + course));
    await sql(`update public.profiles set active=false where id=${q(backup)}`);
    await assert.rejects(plan(backup), /42501/);
    await assert.rejects(save(owner, owner, backup, 1), /22023/);
    const unowned = randomUUID();
    await sql(`insert into public.course_runs(id,template_id,published)
      values (${q(unowned)},${q(template)},true);
      insert into public.course_sessions(course_run_id,starts_at,ends_at)
      values (${q(unowned)},now()+interval '19 hours',now()+interval '21 hours');`);
    assert.equal(await sql("select private.send_course_start_alerts()"), "1");
    assert.equal(await sql(`select notice.user_id from public.notifications notice
      join private.course_start_alerts alert on alert.id=notice.resource_id
      where alert.course_run_id=${q(unowned)} and notice.kind='course_start_escalated'`), owner);
    assert.equal((await plan(owner, unowned)).items[0].version, 0);
    assert.equal(await sql("select has_function_privilege('authenticated','private.send_course_start_alerts()','EXECUTE')"), "f");

    // Recently completed courses must leave space for the outstanding starts.
    // Populate real scheduling and preparation records for 100 finished runs.
    await sql(`
      create temporary table completed_runs as
        select gen_random_uuid() run_id, gen_random_uuid() job_id, gen_random_uuid() claim_id,
          gen_random_uuid() session_id, now() - interval '22 hours' + n * interval '8 minutes' starts_at,
          now() - interval '22 hours' + n * interval '8 minutes' + interval '5 minutes' ends_at
        from generate_series(1,100) n;
      insert into public.course_runs(id,template_id,published,delivery_type,venue)
        select run_id,${q(template)},true,'onsite','Fictional ready venue' from completed_runs;
      insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
        select session_id,run_id,starts_at,ends_at from completed_runs;
      insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,location,
          amount,total_amount,currency,rate_unit,terms,created_by)
        select job_id,run_id,'Fictional finished session','Fictional customer','onsite','filled',
          'Fictional ready venue',100,100,'EUR','fixed_total','Fictional terms',${q(owner)}
        from completed_runs;
      insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)
        select job_id,session_id,starts_at,ends_at from completed_runs;
      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,amount,currency,
          rate_unit,total_amount,terms,terms_version)
        select claim_id,job_id,${q(outsider)},gen_random_uuid(),'confirmed',100,'EUR',
          'fixed_total',100,'Fictional terms',1 from completed_runs;
      insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)
        select claim_id,${q(outsider)},starts_at,ends_at from completed_runs;
      insert into private.course_exam_settings(run_id,required,version,without_exam_version)
        select run_id,false,1,1 from completed_runs;
      insert into private.course_readiness_settings(course_run_id,confirmed_schedule,
          confirmed_staffing,confirmed_by,confirmed_at)
        select run.run_id,private.readiness_schedule(run.run_id),staff.staffing_key,${q(owner)},now()
        from completed_runs run cross join lateral private.course_readiness_staffing(run.run_id) staff;
      insert into private.course_prepared_days(course_run_id,lecturer_id,teaching_day,schedule_key)
        select run.run_id,day.lecturer_id,day.teaching_day,day.schedule_key
        from completed_runs run cross join lateral private.course_preparation_days(run.run_id) day;
      insert into private.course_access_preparation(course_run_id,lecturer_id,access_key)
        select run.run_id,${q(outsider)},private.course_lecturer_access_key(
          run.run_id,${q(outsider)},private.course_readiness_delivery(run.run_id))
        from completed_runs run;
    `);
    const finished = await actor(owner, `
      select count(*) from public.course_runs run
      where run.venue = 'Fictional ready venue'
        and public.course_start_planning(run.id)->'items'->0->>'status' = 'ready'
    `);
    assert.equal(finished, "100");
    const upcoming = (await plan(owner, null)).items;
    assert.ok(upcoming.some(({id, status}) => id === unowned && status === "overdue"));
    assert.ok(upcoming.every(({status}) => status !== "ready"));

    // The trigger accepts the default and other exact IANA names.
    const zoneFixture = randomUUID();
    await sql(`insert into public.organisations(id,name,time_zone)
      values(${q(zoneFixture)},'Fictional zone validation','Australia/Brisbane')`);
    await assert.rejects(sql(`update public.organisations set time_zone='europe/berlin'
      where id=${q(zoneFixture)}`), /22023/);
    console.log("PASS Course start planning uses current requirements and staff; overdue alerts route once to current backup");
});
