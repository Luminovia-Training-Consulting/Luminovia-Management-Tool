/** Current course roles, versioned register and exact checked PDF evidence. */
import assert from "node:assert/strict";
import {randomUUID} from "node:crypto";
import {quoteSql as q, withTestDatabase} from "./testing/database.mjs";
import {assertLmsResponse} from "./testing/premium-lms-contract.mjs";

await withTestDatabase("session_attendance", async ({sql, actor}) => {
    const [admin, teacher, company, participant, outsider] = Array.from({length: 5}, randomUUID);
    const [org, template, run, session, future, job, claim, historicSession, association] = Array.from({length: 9}, randomUUID);
    await sql(`insert into auth.users(id,email,email_confirmed_at) values
      ${[admin,teacher,company,participant,outsider].map((id) => `(${q(id)},${q(id+"@example.invalid")},now())`).join(",")};
      insert into public.user_roles(user_id,role) values
      (${q(admin)},'admin'),(${q(teacher)},'lecturer'),(${q(company)},'client'),
      (${q(participant)},'participant'),(${q(outsider)},'lecturer');
      update public.profiles set display_name='Fictional Learner' where id=${q(participant)};
      insert into public.organisations(id,name) values(${q(org)},'Fictional course company');
      insert into public.client_organisation_memberships(user_id,organisation_id)
        values(${q(company)},${q(org)});
      insert into public.course_templates(id,title,syllabus)
        values(${q(template)},'Fictional attendance class','Safe lab');
      insert into public.course_runs(id,template_id,organisation_id,time_zone)
        values(${q(run)},${q(template)},${q(org)},'Europe/Berlin');
      insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values
        (${q(session)},${q(run)},now()-interval '2 hours',now()-interval '1 hour'),
        (${q(historicSession)},${q(run)},now()-interval '4 hours',now()-interval '3 hours'),
        (${q(future)},${q(run)},now()+interval '1 day',now()+interval '1 day 1 hour');
      insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)
        values(${q(job)},${q(run)},'Fictional job','Fictional company','online','filled',100,'EUR','fixed_total',100,'Fictional terms');
      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version)
        values(${q(claim)},${q(job)},${q(teacher)},${q(randomUUID())},100,'EUR','fixed_total',100,'Fictional terms',1);
      insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
        values(${q(run)},${q(participant)},'enrolled',${q(admin)});
      insert into private.company_participant_link_requests(
        id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
        values(${q(association)},${q(org)},${q(admin)},${q(randomUUID())},
          (select luminovia_user_id from public.profiles where id=${q(participant)}),
          ${q(participant)},'accepted',now()+interval '14 days');
      insert into private.company_participant_memberships(
        organisation_id,user_id,status,link_request_id,invited_by,joined_at,version)
        values(${q(org)},${q(participant)},'active',${q(association)},${q(admin)},now(),1);
      -- A retained pre-register correction predates register status, times and notes.
      insert into private.course_attendance_audit(session_id,user_id,actor_id,old_state,new_state,reason)
        values(${q(historicSession)},${q(participant)},${q(teacher)},
          jsonb_build_object('session_id',${q(historicSession)},'user_id',${q(participant)},
            'state','reported','minutes',0,'version',1,'updated_at',now()-interval '4 hours'),
          jsonb_build_object('state','attended','minutes',60),'Fictional retained verification');`);
    const rpc = async (who, name, args) => JSON.parse(await actor(who,
        `select to_jsonb(public.${name}(${args.join(",")}))`,"aal1"));
    await rpc(admin,"set_company_premium",[q(org),"true","0",q(randomUUID())]);
    const register = async (who, target=session) => {
        const result = await rpc(who,"course_session_register",[q(run),q(target)]);
        assertLmsResponse("course_session_register",result);
        return result;
    };
    const save = (who,status,version,extra={}) => rpc(who,"save_course_session_attendance",[
        q(run),q(extra.session ?? session),q(extra.user ?? participant),q(status),
        extra.arrival ?? "null",extra.departure ?? "null",q(extra.note ?? ""),
        q(extra.reason ?? ""),String(version),
    ]);
    assert.equal((await register(admin)).rows.length,1);
    assert.equal((await register(company)).rows[0].name.length>0,true);
    assert.equal((await register(teacher)).time_zone,"Europe/Berlin");
    await assert.rejects(register(participant),/42501/);
    await assert.rejects(register(outsider),/42501/);
    await assert.rejects(register(admin,randomUUID()),/42501/);
    await assert.rejects(save(participant,"present",0),/42501/);
    await assert.rejects(save(outsider,"present",0),/42501/);
    await assert.rejects(save(admin,"present",0,{user:outsider}),/42501/);
    await assert.rejects(save(admin,"present",0,{session:future}),/42501/);
    const first = await save(teacher,"present",0,{note:"Arrived on time"});
    assert.equal(first.version,1);
    assert.equal(first.minutes,60);
    const firstHistory = (await register(teacher)).history[0];
    assert.deepEqual(firstHistory.old_state,{
        session_id:null,user_id:null,state:null,minutes:null,version:null,updated_at:null,
        register_status:null,arrival_at:null,departure_at:null,staff_note:null,
    });
    assert.equal(firstHistory.new_state.staff_note,"Arrived on time");
    assert.equal(firstHistory.actor_id,teacher);
    await assert.rejects(save(company,"absent",0,{reason:"Corrected"}),/PT409/);
    await assert.rejects(save(company,"excused",1,{reason:""}),/22023/);
    const corrected = await save(company,"excused",1,{reason:"Medical excuse"});
    assert.equal(corrected.version,2);
    assert.equal(corrected.minutes,0);
    const personal = async (viewer) => {
        const workspace = await rpc(viewer,"course_workspace",[q(run)]);
        assertLmsResponse("course_workspace",workspace);
        assert.deepEqual(workspace.roster,[]);
        assert.deepEqual(workspace.attendance_history,[]);
        const row = workspace.sessions.find((item) => item.id === session);
        assert.ok(row);
        assert.ok(!Object.hasOwn(row,"staff_note") && !Object.hasOwn(row,"reason"));
        return row;
    };
    assert.equal((await personal(participant)).personal_register_status,"excused");
    assert.equal((await register(admin)).rows[0].status,"excused");
    assert.equal(await sql(`select state from private.course_attendance
      where session_id=${q(session)} and user_id=${q(participant)}`),"absent");
    const companyRegister = await register(company);
    assert.deepEqual(companyRegister.history, []);
    assert.equal(companyRegister.rows[0].status, "excused");
    assert.equal(companyRegister.rows[0].version, 2);
    for (const staff of [teacher, admin]) {
        const {history} = await register(staff);
        assert.equal(history.length, 2);
        assert.equal(history[0].actor_id, company);
        assert.equal(history[0].reason, "Medical excuse");
        assert.equal(history[0].old_state.staff_note, "Arrived on time");
    }
    await rpc(teacher,"course_workspace_action",[q(run),q("attendance_verify"),
        q(JSON.stringify({session_id:session,user_id:participant,state:"attended",minutes:60,reason:"Legacy correction"})),"2"]);
    assert.equal((await register(company)).rows[0].status,"present");
    const late = await save(admin,"present",3,{arrival:"now()-interval '1 hour 30 minutes'",reason:"Late arrival"});
    assert.equal(late.minutes,30);
    assert.equal((await register(company)).rows[0].version,4);
    const [historic] = (await register(teacher,historicSession)).history;
    assert.equal(historic.old_state.state,"reported");
    assert.equal(Object.hasOwn(historic.old_state,"staff_note"),false);
    assert.deepEqual(historic.new_state,{state:"attended",minutes:60});
    const staffWorkspace = await rpc(teacher,"course_workspace",[q(run)]);
    assertLmsResponse("course_workspace",staffWorkspace);
    assert.equal(staffWorkspace.attendance_history.length,5);
    assert.ok(staffWorkspace.attendance_history.every((entry) => !Object.hasOwn(entry,"actor_id")));
    for (const viewer of [participant,company]) {
        const workspace = await rpc(viewer,"course_workspace",[q(run)]);
        assertLmsResponse("course_workspace",workspace);
        assert.deepEqual(workspace.attendance_history,[]);
        if (viewer === participant) assert.deepEqual(workspace.roster,[]);
    }
    await assert.rejects(register(participant,historicSession),/42501/);
    await assert.rejects(actor(participant, "set local request.path='/rpc/course_session_register'; select public.require_portal_access()"), /42501/);
    const [peer, peerSession] = Array.from({length:2},randomUUID);
    await sql(`insert into public.course_runs(id,template_id,organisation_id) values(${q(peer)},${q(template)},${q(org)});
      insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
        values (${q(peerSession)},${q(peer)},now()-interval '6 hours',now()-interval '5 hours');
      insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
        values(${q(peer)},${q(participant)},'enrolled',${q(admin)});`);
    const classify = await rpc(company,"set_course_class",[q(run),"null",q("Fictional shared class"),"0"]);
    await rpc(company,"set_course_class",[q(peer),q(classify.current.id),"null","0"]);
    await rpc(company,"save_course_session_attendance",[
      q(peer),q(peerSession),q(participant),q("absent"),"null","null",q("private note"),q(""),"0",
    ]);
    const summary = async (who, target=run, after=null) => {
      const output = await rpc(who,"course_attendance_summary",[q(target),after ? q(after) : "null"]);
      assertLmsResponse("course_attendance_summary",output);
      return output;
    };
    const classTotals = await summary(company);
    assert.deepEqual(classTotals, {
      class_name:"Fictional shared class", course_count:2, next_after:null,
      rows:[{user_id:participant,name:"Fictional Learner",present:1,absent:1,excused:0,minutes:30}],
    });
    assert.deepEqual(await summary(admin),classTotals);
    const teacherTotals = await summary(teacher);
    assert.equal(teacherTotals.class_name, null);
    assert.deepEqual(teacherTotals.rows,[{...classTotals.rows[0],absent:0}]);
    assert.deepEqual((await summary(company,run,participant)).rows,[]);
    await assert.rejects(summary(participant),/42501/);
    await assert.rejects(summary(outsider),/42501/);
    await assert.rejects(summary(teacher,peer),/42501/);
    const live = randomUUID();
    await sql(`insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
      values(${q(live)},${q(peer)},now()-interval '10 minutes',now()+interval '50 minutes');`);
    const projected = await rpc(company,"save_course_session_attendance",[
      q(peer),q(live),q(participant),q("present"),"now()-interval '5 minutes'","null",q(""),q(""),"0",
    ]);
    assert.ok(projected.minutes > 50);
    const current = (await summary(company)).rows[0];
    assert.ok(current.minutes >= 35 && current.minutes <= 37, "The ongoing session only adds elapsed minutes");

    console.log("PASS linked class totals exclude unassigned courses for instructors, exclude private notes and agree with OpenAPI");
    console.log("PASS Published OpenAPI accepts current and retained attendance receipts; learner responses disclose no correction history");
    const [document,version,foreignDocument,foreignVersion] = Array.from({length:4},randomUUID);
    await sql(`insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values(${q(document)},${q(teacher)},${q(teacher)},'personal','material','Roster.pdf','application/pdf',10,'clean',${q(randomUUID())}),
      (${q(foreignDocument)},${q(outsider)},${q(outsider)},'personal','material','Foreign.pdf','application/pdf',10,'clean',${q(randomUUID())});
      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status)
      values(${q(version)},${q(document)},${q(teacher)},${q(randomUUID())},1,'attendance/fictional.pdf','Roster.pdf','application/pdf',10,repeat('a',64),'clean'),
      (${q(foreignVersion)},${q(foreignDocument)},${q(outsider)},${q(randomUUID())},1,'attendance/foreign.pdf','Foreign.pdf','application/pdf',10,repeat('b',64),'clean');
      update public.documents set current_version_id=case id
        when ${q(document)}::uuid then ${q(version)}::uuid else ${q(foreignVersion)}::uuid end
        where id in (${q(document)},${q(foreignDocument)});`);
    await sql(`update public.document_versions set mime_type='text/plain' where id=${q(version)}`);
    await assert.rejects(rpc(teacher,"attach_course_session_evidence",[q(run),q(session),q(version)]),/42501/);
    await sql(`update public.document_versions set mime_type='application/pdf' where id=${q(version)}`);
    await assert.rejects(rpc(teacher,"attach_course_session_evidence",[q(run),q(session),q(foreignVersion)]),/42501/);
    await assert.rejects(rpc(participant,"attach_course_session_evidence",[q(run),q(session),q(version)]),/42501/);
    const attached = await rpc(teacher,"attach_course_session_evidence",[q(run),q(session),q(version)]);
    assert.equal(attached.version_id,version);
    assert.equal((await rpc(teacher,"attach_course_session_evidence",[q(run),q(session),q(version)])).id,attached.id);
    assert.equal(await sql(`select count(*) from public.audit_events
      where action='course.attendance_evidence_attached' and resource_id=${q(session)}`),"1");
    assert.equal((await register(company)).evidence[0].resource_id,attached.resource_id);
    await assert.rejects(sql(`update public.documents set deleted_at=now()
      where id=${q(document)}`),/Retained attendance evidence cannot be deleted/);
    await assert.rejects(sql(`update private.course_resources set removed_at=now()
      where id=${q(attached.resource_id)}`),/Retained attendance evidence cannot be unshared/);
    await assert.rejects(rpc(participant,"course_document_access",[q("resource"),q(attached.resource_id)]),/42501/);
    assert.equal((await rpc(company,"course_document_access",[q("resource"),q(attached.resource_id)])).sha256,repeat("a",64));
    const beforeImport = (await register(company)).rows[0];
    const importRow = {user_id:participant,status:"present",arrival_at:null,departure_at:null,
        note:"Fictional CSV correction",reason:"Paper register confirmed",expected_version:beforeImport.version};
    const importRows = (who, rows) => rpc(who,"import_course_session_attendance",[q(run),q(session),q(JSON.stringify(rows))]);
    await assert.rejects(importRows(participant,[importRow]),/42501/);
    await assert.rejects(importRows(company,[importRow,importRow]),/22023/);
    await assert.rejects(importRows(company,[{...importRow,arrival_at:"2026-11-20T02:30"}]),/22023/);
    await assert.rejects(importRows(company,[importRow,{...importRow,user_id:outsider,expected_version:0}]),/42501/);
    assert.deepEqual((await register(company)).rows[0],beforeImport);
    assert.deepEqual(await importRows(company,[importRow]),{saved:1});
    assert.equal((await register(company)).rows[0].note,"Fictional CSV correction");
    await assert.rejects(importRows(company,[importRow]),/PT409/);
    const exportSession = (who, target = session) =>
        rpc(who, "course_document_access", [q("attendance_session"), q(target)]);
    const report = await exportSession(company);
    assert.equal(report.report_scope, "session");
    assert.equal(report.id, run);
    for (const who of [teacher, admin]) assert.deepEqual(await exportSession(who), report);
    assert.deepEqual(report.sessions.map((record) => record.id), [session]);
    assert.equal(report.roster[0].sessions[0].status, "present");
    assert.equal(report.roster[0].sessions[0].minutes, 60);
    assert.doesNotMatch(JSON.stringify(report), /Fictional CSV correction|Roster\.pdf|Paper register confirmed/);
    assert.equal((await exportSession(company, historicSession)).roster[0].sessions[0].status, null);
    for (const who of [participant, outsider]) await assert.rejects(exportSession(who), /42501/);
    await assert.rejects(exportSession(company, run), /42501/);
    const legacy = await rpc(admin, "course_document_access", [q("attendance"), q(run)]);
    assert.equal(legacy.sessions.length, 3);
    console.log("PASS internal exact-session export preserves the existing course report and denies non-staff access");
    const expectedStandardVersion = (await register(company)).rows[0].version;
    const toggle = actor(admin, `select public.set_company_premium(${q(org)},false,1,${q(randomUUID())});select pg_sleep(0.7)`);
    let holdsPremiumLock = false;
    for (let index = 0; index < 30 && !holdsPremiumLock; index++) {
        holdsPremiumLock = await sql(`select exists(select 1 from pg_stat_activity
          where datname=current_database() and pid<>pg_backend_pid() and wait_event='PgSleep')`) === "t";
        if (!holdsPremiumLock) await new Promise((resolve) => setTimeout(resolve, 20));
    }
    assert.equal(holdsPremiumLock, true);
    const lateSave = save(teacher,"present",expectedStandardVersion,{reason:"Concurrent edit"});
    await Promise.all([toggle, lateSave]);
    const standardRegister = await register(company);
    const standardOwn = await personal(participant);
    assert.equal(standardOwn.attendance,"attended");
    assert.equal(standardOwn.personal_register_status,"present");
    assert.ok(standardOwn.minutes>0);
    const secondLearner = randomUUID(), secondAssociation = randomUUID();
    await sql(`insert into auth.users(id,email,email_confirmed_at)
       values (${q(secondLearner)},${q(secondLearner+"@example.invalid")},now());
       insert into public.user_roles(user_id,role) values (${q(secondLearner)},'participant');
       insert into private.company_participant_link_requests(
         id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
       values (${q(secondAssociation)},${q(org)},${q(admin)},${q(randomUUID())},
         (select luminovia_user_id from public.profiles where id=${q(secondLearner)}),
         ${q(secondLearner)},'accepted',now()+interval '14 days');
       insert into private.company_participant_memberships(
         organisation_id,user_id,status,link_request_id,invited_by,joined_at,version)
       values (${q(org)},${q(secondLearner)},'active',${q(secondAssociation)},${q(admin)},now(),1);
       insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
       values (${q(run)},${q(secondLearner)},'enrolled',${q(admin)})`);
    const untouched = await personal(secondLearner);
    assert.equal(untouched.attendance,null);
    assert.equal(untouched.personal_register_status,null);
    assert.equal(untouched.minutes,null);
    await assert.rejects(register(secondLearner), /42501/);
    await sql(`delete from public.course_enrolments where course_run_id=${q(run)} and user_id=${q(secondLearner)}`);
    await assert.rejects(personal(secondLearner), /42501/);
    console.log("PASS Standard and Premium personal attendance disclose only the current learner’s marks and no staff notes");
    assert.deepEqual(standardRegister.evidence, []);
    const standardReport = await exportSession(company);
    assert.deepEqual(standardReport.sessions.map((record) => record.id), [session]);
    assert.equal(standardReport.roster[0].sessions[0].status, "present");
    assert.doesNotMatch(JSON.stringify(standardReport), /Concurrent edit|Roster\.pdf|Paper register confirmed/);
    for (const who of [participant, outsider]) await assert.rejects(exportSession(who), /42501/);
    await assert.rejects(save(teacher,"present",expectedStandardVersion,{reason:"Retest"}),/PT409/);
    await assert.rejects(rpc(company,"course_document_access",[q("resource"),q(attached.resource_id)]),/42501/);
});

function repeat(value, count) { return value.repeat(count); }
