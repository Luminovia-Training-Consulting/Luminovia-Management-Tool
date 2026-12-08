/** Disposable PostgreSQL review, contact pagination and separate case-link acceptance. */
import assert from "node:assert/strict";
import {randomUUID} from "node:crypto";
import {quoteSql as q, withTestDatabase} from "./testing/database.mjs";

await withTestDatabase("deletion_review", async ({actor,sql}) => {
    const [admin, manager, lecturer, company, otherCompany, template, run, ticket, enquiry,
        source, replacement, unavailable, foreign] = Array.from({length:13},randomUUID);
    const original = JSON.stringify({topic:"Fictional training",message:"Preserve this submission"});
    await sql(`
      insert into auth.users(id,email) values
        ${[admin,manager,lecturer].map(id => `(${q(id)},${q(id + "@example.invalid")})`).join(",")};
      insert into public.user_roles(user_id,role) values
        (${q(admin)},'admin'),(${q(manager)},'management'),(${q(lecturer)},'lecturer');
      insert into public.organisations(id,name) values
        (${q(company)},'Fictional company'),(${q(otherCompany)},'Other company');
      insert into public.course_templates(id,title) values(${q(template)},'Reusable template');
      insert into public.course_runs(id,template_id,organisation_id,published) values
        (${q(run)},${q(template)},${q(company)},false);
      insert into public.course_sessions(course_run_id,starts_at,ends_at)
        values(${q(run)},'2090-03-10T09:00:00Z','2090-03-10T17:00:00Z');
      insert into public.organisation_contacts(id,organisation_id,name,archived_at) values
        (${q(source)},${q(company)},'Replacing this contact',null),
        (${q(replacement)},${q(company)},'Z %_ Replacement',null),
        (${q(unavailable)},${q(company)},'Z %_ Archived',now()),
        (${q(foreign)},${q(otherCompany)},'Z %_ Other company',null);
      insert into public.organisation_contacts(organisation_id,name)
        select ${q(company)},'Contact ' || lpad(i::text,3,'0') from generate_series(1,105) i;
      insert into private.course_workspace_settings(run_id,contact_id) values(${q(run)},${q(source)});
      insert into private.company_dispatch_settings(organisation_id,contact_id) values(${q(company)},${q(source)});
      insert into private.support_tickets(id,requester_id,category,title,description,course_run_id)
        values(${q(ticket)},${q(admin)},'scheduling','Independent ticket','Fictional notes',${q(run)});
      insert into private.website_enquiries(id,sender_hash,submission_id,payload,status,organisation_id,course_run_id)
        values(${q(enquiry)},repeat('f',64),gen_random_uuid(),${q(original)},'converted',${q(company)},${q(run)});
    `);

    const call = (who,name,...args) => actor(who,`select public.${name}(${args.join(",")})`);
    const rpc = (...args) => call(...args).then(JSON.parse);
    const preview = (kind,id,who=admin) => rpc(who,"deletion_preview",q(kind),q(id));
    const contact = await preview("organisation_contact",source,manager);
    const choices = (who,search="",cursor=null) =>
        rpc(who,"deletion_contact_choices",q(contact.plan_id),q(search),cursor ? q(cursor) : "null");
    assert.equal(contact.contact_reassignment.has_more,true);
    const first = await choices(manager);
    assert.deepEqual(first.items,contact.contact_reassignment.replacements);
    const second = await choices(manager,"",first.next_cursor);
    assert.equal(second.items.length,6);
    assert.equal(second.next_cursor,null);
    assert.equal(second.items.at(-1).id,replacement);
    assert.deepEqual(await choices(manager,"%_"),{
        items:[{id:replacement,name:"Z %_ Replacement"}],
        next_cursor:null,
    });
    await assert.rejects(choices(manager,"",foreign),/40001/);
    await assert.rejects(choices(admin),/22023/);
    await sql(`delete from public.user_roles where user_id=${q(manager)} and role='management'`);
    await assert.rejects(choices(manager),/42501/);
    await sql(`insert into public.user_roles(user_id,role) values (${q(manager)},'management')`);
    assert.deepEqual(await rpc(manager,"reassign_organisation_contact",q(contact.plan_id),q(replacement)),
        {course_count:1,company_default_count:1});
    await assert.rejects(choices(manager),/22023/);
    assert.equal((await preview("organisation_contact",source,manager)).can_confirm,true);

    const blocked = await preview("course_run",run);
    assert.equal(blocked.can_confirm,false);
    assert.deepEqual(blocked.course_reference_links,{support_ticket_ids:[ticket],enquiry_id:enquiry});
    const companyPlan = await preview("organisation",company);
    assert.equal(companyPlan.can_confirm,false);
    for (const relation of ["private.website_enquiries","private.support_tickets"]) {
        assert.equal(companyPlan.counts[relation] ?? 0,0);
        assert.ok(companyPlan.blockers.some(({kind,count}) => kind===relation && count===1));
    }

    const unlink = (who,runId,version,request,reason="Remove the reviewed draft link") => call(who,"manage_enquiry",
        q(enquiry),q("unlink_course"),q(JSON.stringify({run_id:runId,reason})),version,q(request));
    const detail = () => rpc(admin,"enquiry_detail",q(enquiry));
    await assert.rejects(unlink(lecturer,run,1,randomUUID()),/42501/);
    await assert.rejects(unlink(admin,randomUUID(),1,randomUUID()),/PT409/);
    assert.equal((await detail()).can_unlink_course,true);
    await sql(`update public.course_runs set published=true where id=${q(run)}`);
    assert.equal((await detail()).can_unlink_course,false);
    await assert.rejects(unlink(admin,run,1,randomUUID()),/PT409/);
    await sql(`update public.course_runs set published=false where id=${q(run)}`);
    const request = randomUUID();
    assert.equal(await unlink(admin,run,1,request),enquiry);
    assert.equal(await unlink(admin,run,1,request),enquiry);
    assert.deepEqual((await detail()).payload,JSON.parse(original));
    assert.equal((await detail()).organisation_id,company);
    assert.equal((await detail()).status,"reviewing");
    assert.equal((await detail()).course_run_id,null);
    assert.deepEqual((await detail()).history.map(({action}) => action),["unlink_course"]);

    await call(admin,"update_support_ticket",q(ticket),q("links"),
        q(JSON.stringify({partial:true, course_run_id:null})),1,q(randomUUID()));
    const ready = await preview("course_run",run);
    assert.equal(ready.can_confirm,true);
    assert.equal(ready.course_reference_links,undefined);
    const operation = await rpc(admin,"deletion_confirm",q(ready.plan_id),q(randomUUID()),q("DELETE"));
    const permit = await rpc(admin,"deletion_execution",q(operation.operation_id));
    const args = `${q(operation.operation_id)},${q(permit.permit_id)}`;
    const service = (body) => sql(`begin;set local role service_role;
      set local request.jwt.claims='{"role":"service_role"}';${body};commit;`);
    await service(`select public._deletion_apply(${args})`);
    assert.equal(JSON.parse(await service(`select public._deletion_complete(${args},true,true)`)).status,"completed");
    assert.equal(await sql(`select count(*) from private.support_tickets where id=${q(ticket)}`),"1");
    assert.equal(await sql(`select count(*) from private.website_enquiries where id=${q(enquiry)}`),"1");
    assert.equal(await sql(`select count(*) from public.course_templates where id=${q(template)}`),"1");
    console.log("PASS full replacement selection, retained evidence, reviewed unlink and confirmed course deletion");
});
