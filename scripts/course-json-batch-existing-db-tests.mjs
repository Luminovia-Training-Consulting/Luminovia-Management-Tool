/** Check exact, paged-import duplicate discovery in an isolated database. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("course_batch_existing", async ({ sql, actor }) => {
    const [manager, company, lecturer, org, otherOrg, template, otherTemplate,
        imported, parallel, elsewhere, job, request] = Array.from({length: 12}, randomUUID);
    const title = "Fictional imported block";
    const sessions = [
        {starts_at: "2029-03-26T09:00:00+02:00", ends_at: "2029-03-26T12:00:00+02:00"},
        {starts_at: "2029-03-27T09:00:00+02:00", ends_at: "2029-03-27T12:00:00+02:00"},
    ];
    await sql(`insert into auth.users(id,email_confirmed_at) values (${q(manager)},now()),(${q(company)},now()),(${q(lecturer)},now());
      insert into public.user_roles(user_id,role) values (${q(manager)},'management'),(${q(company)},'client'),(${q(lecturer)},'lecturer');
      insert into public.organisations(id,name) values (${q(org)},'Fictional first company'),(${q(otherOrg)},'Fictional second company');
      insert into public.client_organisation_memberships(user_id,organisation_id) values (${q(company)},${q(org)});
      insert into public.course_templates(id,title,owner_organisation_id) values (${q(template)},${q(title)},${q(org)}),(${q(otherTemplate)},${q(title)},${q(otherOrg)});
      insert into public.course_runs(id,template_id,organisation_id) values (${q(imported)},${q(template)},${q(org)}),(${q(parallel)},${q(template)},${q(org)}),(${q(elsewhere)},${q(otherTemplate)},${q(otherOrg)});
      insert into public.course_sessions(course_run_id,starts_at,ends_at)
      select ids.id, slots.starts_at, slots.ends_at from unnest(array[${q(imported)}::uuid,${q(parallel)}::uuid,${q(elsewhere)}::uuid]) ids(id)
        cross join jsonb_to_recordset(${q(JSON.stringify(sessions))}::jsonb) slots(starts_at timestamptz,ends_at timestamptz);
      insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,amount,total_amount,currency,rate_unit,terms)
        values (${q(job)},${q(imported)},${q(title)},'Fictional first company','online',500,500,'EUR','fixed_total','Fictional terms');
      insert into public.job_sessions(job_id,starts_at,ends_at)
        select ${q(job)}, starts_at,ends_at from jsonb_to_recordset(${q(JSON.stringify(sessions))}::jsonb) slots(starts_at timestamptz,ends_at timestamptz);
      insert into private.client_course_requests(id,organisation_id,requested_by,client_id,payload,creation_options)
        values (${q(request)},${q(org)},${q(company)},gen_random_uuid(),${q(JSON.stringify({title,sessions}))}::jsonb,'{}');`);
    const run = {key: "1:course_run", kind: "course_run", organisation_id: org, title: title.toUpperCase(), sessions: [...sessions].reverse()};
    const offer = {...run,key: "1:job",kind: "job"};
    const source = {...run,key: "2:course_template",kind: "course_template",sessions: []};
    const query = (who, items) => actor(who, `select public.course_json_batch_existing(${q(JSON.stringify(items))}::jsonb);`).then(JSON.parse);

    const staff = await query(manager,[run,offer,source]);
    assert.deepEqual(staff[run.key].map(({id}) => id),[imported,parallel].sort());
    assert.deepEqual(staff[offer.key],[{id:job,label:title,kind:"job"}]);
    assert.deepEqual(staff[source.key],[{id:template,label:title,kind:"course_template"}]);
    assert.deepEqual((await query(manager,[{...run,organisation_id:otherOrg}]))[run.key],[{id:elsewhere,label:title,kind:"course_run"}]);

    const ownCompany = await query(company,[run,offer,source]);
    assert.equal(ownCompany[run.key].length,2);
    assert.ok(ownCompany[offer.key].some(({id,kind}) => id === request && kind === "client_request"));
    assert.equal(ownCompany[source.key][0].id,template);
    await assert.rejects(query(company,[{...run,organisation_id:otherOrg}]),/42501/);
    await assert.rejects(query(lecturer,[run]),/42501/);

    const unmatched = {...run,sessions:[sessions[0]]};
    assert.deepEqual(await query(manager,[unmatched]),{[run.key]:[]});
    const equivalent = {...run,sessions:sessions.map(slot => ({
        starts_at: new Date(slot.starts_at).toISOString(), ends_at: new Date(slot.ends_at).toISOString(),
    }))};
    assert.deepEqual((await query(manager,[equivalent]))[run.key],staff[run.key]);
    await assert.rejects(query(manager,[run,run]),/22023/);
    await assert.rejects(query(manager,[{...run,sessions:[{...sessions[0],starts_at:"2029-03-26T09:00:00"}]}]),/22023/);
    await assert.rejects(query(manager,Array.from({length:241},(_, i) => ({...run,key:`item-${i}`}))),/22023/);
    await assert.rejects(actor(manager,`set local request.method='GET';
        select public.course_json_batch_existing(${q(JSON.stringify([run]))}::jsonb);`),/PT405/);
    assert.deepEqual(JSON.parse(await actor(manager,`set local request.method='POST';
        select public.course_json_batch_existing(${q(JSON.stringify([run]))}::jsonb);`)),{[run.key]:staff[run.key]});
    assert.equal(await sql("select has_function_privilege('anon','public.course_json_batch_existing(jsonb)','EXECUTE')"),"f");
    console.log("PASS Batch preview matches complete schedules and retains parallel groups while enforcing current company/role isolation");

    const newPackage = {
        format:"luminovia.course", version:1, course:{title:"Fictional concurrent batch",description:"A reviewed new course"},
        run:{time_zone:"Europe/Berlin",delivery_type:"online",sessions}, materials:[],
    };
    const importBatch = (who, key, payload, copy = false, client = false) => actor(who,`select public.${client ? "company_" : ""}import_course_json_batch_item(
        ${q(key)},${q(org)},${q(JSON.stringify(payload))}::jsonb,${client ? "" : "false,"}${copy});`).then(JSON.parse);
    const managerKey = randomUUID();
    const companyKey = randomUUID();
    const outcomes = await Promise.allSettled([
        importBatch(manager,managerKey,newPackage), importBatch(company,companyKey,newPackage,false,true),
    ]);
    const committed = outcomes.filter(({status}) => status === "fulfilled");
    const rejected = outcomes.filter(({status}) => status === "rejected");
    assert.equal(committed.length,1);
    assert.match(String(rejected[0].reason),/PT409.*course_json_existing_match/);
    const preferred = outcomes[0].status === "fulfilled";
    assert.deepEqual(await importBatch(preferred ? manager : company,preferred ? managerKey : companyKey,newPackage,false,!preferred),committed[0].value);
    const copy = await importBatch(manager,randomUUID(),newPackage,true);
    assert.notEqual(copy.course_run_id,committed[0].value.course_run_id);
    assert.equal(await sql(`select count(*) from public.course_runs run join public.course_templates template on template.id=run.template_id
        where template.title='Fictional concurrent batch' and run.organisation_id=${q(org)}`),"2");
    await assert.rejects(importBatch(lecturer,randomUUID(),newPackage,true),/42501/);
    console.log("PASS Concurrent guarded import creates one record, exact retries replay, and a reviewed additional copy requires a positive choice");
});
