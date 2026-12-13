/** Publish staffed drafts through the real assignment and offer RPCs. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";
import { takeoverLecturerFixtures } from "./testing/takeover-fixtures.mjs";

await withTestDatabase("staffed_course_publication", async ({ sql, actor }) => {
  const [
    admin,
    manager,
    fixed,
    peer,
    observer,
    companyUser,
    company,
    template,
  ] = Array.from({ length: 8 }, randomUUID);
  const roles = [
    [admin, "admin"],
    [manager, "management"],
    [fixed, "lecturer"],
    [peer, "lecturer"],
    [observer, "lecturer"],
    [companyUser, "client"],
  ];
  await sql(`
    insert into auth.users(id,email,email_confirmed_at) values
      ${roles.map(([id]) => `(${q(id)},${q(id + "@example.invalid")},now())`).join(",")};
    insert into public.user_roles(user_id,role) values
      ${roles.map(([id, role]) => `(${q(id)},${q(role)})`).join(",")};
    insert into public.organisations(id,name) values (${q(company)},'Fictional customer');
    insert into public.client_organisation_memberships(user_id,organisation_id)
      values (${q(companyUser)},${q(company)});
    insert into public.course_templates(id,title) values (${q(template)},'Fictional course');
  `);
  await takeoverLecturerFixtures(sql, [peer, observer]);

  /** Create a normal course offer with one lecturer position. */
  const createDraft = async (label, start, originActor = null) => {
    const [run, job] = Array.from({ length: 2 }, randomUUID);
    await sql(`
      begin;
      ${originActor ? `select set_config('request.jwt.claims', ${q(JSON.stringify({ sub: originActor, role: "authenticated", aal: "aal1" }))}, true);` : ""}
      insert into public.course_runs(id,template_id,organisation_id,published) values
        (${q(run)},${q(template)},${q(company)},false);
      insert into public.course_sessions(course_run_id,starts_at,ends_at) values
        (${q(run)},${q(start)}::timestamptz,${q(start)}::timestamptz + interval '1 hour'),
        (${q(run)},${q(start)}::timestamptz + interval '1 day',${q(start)}::timestamptz + interval '1 day 1 hour');
      insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms,requires_contract)
      values (${q(job)},${q(run)},${q(label)},'Fictional customer','online','draft',100,'EUR','fixed_total',100,'Fictional terms',true);
      insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)
      select ${q(job)},id,starts_at,ends_at from public.course_sessions
      where course_run_id=${q(run)};
      commit;
    `);
    return { run, job };
  };
  const rpc = (who, operation) =>
    actor(who, `select to_jsonb(public.${operation})`).then(JSON.parse);
  const preview = (who, draft) =>
    rpc(who, `course_offer_publication_preview(${q(draft.job)})`);
  const version = (draft) =>
    sql(`select lifecycle_version from public.jobs where id=${q(draft.job)}`);
  const state = (draft) =>
    sql(`select status from public.jobs where id=${q(draft.job)}`);
  const assignedCalendar = (claimId) =>
    sql(`select jsonb_agg(to_jsonb(session) order by session.id)::text
      from public.assignment_sessions session where session.claim_id=${q(claimId)}`).then(
      JSON.parse,
    );
  const claimSnapshot = (claimId) =>
    sql(
      `select to_jsonb(claim)::text from public.job_claims claim where id=${q(claimId)}`,
    ).then(JSON.parse);
  const visibleOffers = async (viewer = peer) =>
    (await rpc(viewer, "job_offers()")).map(({ id }) => id);
  const assign = async (draft, who = manager) =>
    rpc(
      who,
      `manual_assign_job_with_exception(${q(draft.job)},${q(fixed)},1,${await version(draft)},${q(randomUUID())})`,
    );
  const publish = (who, draft, expected, request = randomUUID()) =>
    rpc(
      who,
      `manage_job_offer(${q(draft.job)},'published',${expected},${q(request)},'{}'::jsonb)`,
    );

  const full = await createDraft(
    "Fictional fully staffed course",
    "2062-02-01T10:00Z",
  );
  const open = await createDraft(
    "Fictional course needing a lecturer",
    "2062-03-01T10:00Z",
  );
  const companyDraft = await createDraft(
    "Fictional company course needing content",
    "2062-04-01T10:00Z",
    companyUser,
  );
  assert.equal(
    await sql(
      `select creation_origin from public.course_runs where id=${q(companyDraft.run)}`,
    ),
    "company",
  );

  const fullAssignment = await assign(full);
  const companyAssignment = await assign(companyDraft);
  for (const assignment of [fullAssignment, companyAssignment]) {
    assert.equal(assignment.status, "confirmed");
    assert.equal((await assignedCalendar(assignment.claim_id)).length, 2);
  }
  assert.deepEqual(await visibleOffers(), []);
  assert.equal(await state(full), "draft");
  assert.equal(await state(open), "draft");
  assert.equal((await preview(manager, full)).fully_staffed, true);
  assert.equal((await preview(manager, open)).fully_staffed, undefined);
  assert.equal((await preview(manager, companyDraft)).content_ready, false);

  const fullSnapshot = await claimSnapshot(fullAssignment.claim_id);
  const fullCalendar = await assignedCalendar(fullAssignment.claim_id);
  const fullVersion = await version(full);
  const openVersion = await version(open);
  const companyVersion = await version(companyDraft);
  await assert.rejects(publish(peer, full, fullVersion), /42501/);
  await assert.rejects(
    publish(manager, companyDraft, companyVersion),
    /company_offer_content_required/,
  );
  assert.equal(await state(companyDraft), "draft");
  await assert.rejects(
    publish(manager, full, Number(fullVersion) - 1),
    /40001/,
  );

  const request = randomUUID();
  assert.equal(await publish(admin, full, fullVersion, request), full.job);
  assert.equal(await publish(admin, full, fullVersion, request), full.job);
  assert.equal(await publish(manager, open, openVersion), open.job);
  assert.equal(await state(full), "filled");
  assert.equal(await state(open), "published");
  assert.equal(
    await sql(
      `select count(*) from public.course_runs where id in (${q(full.run)},${q(open.run)}) and published`,
    ),
    "0",
  );
  assert.deepEqual(await visibleOffers(), [open.job]);
  await assert.rejects(rpc(peer, `job_detail(${q(full.job)})`), /42501/);
  assert.equal((await rpc(fixed, `job_detail(${q(full.job)})`)).id, full.job);
  assert.equal(
    await sql(
      `select count(*) from public.audit_events where resource_id=${q(full.job)} and action='job.lifecycle.published'`,
    ),
    "1",
  );
  assert.deepEqual(await claimSnapshot(fullAssignment.claim_id), fullSnapshot);
  assert.deepEqual(
    await assignedCalendar(fullAssignment.claim_id),
    fullCalendar,
  );

  const peerDetails = await rpc(peer, `job_detail(${q(open.job)})`);
  assert.equal(peerDetails.confirmed_count, 0);
  assert.equal(peerDetails.open_positions, 1);
  const peerClaim = await rpc(
    peer,
    `claim_job(${q(open.job)},${q(randomUUID())},${peerDetails.terms_version})`,
  );
  assert.equal(peerClaim.status, "confirmed");
  assert.equal((await assignedCalendar(peerClaim.claim_id)).length, 2);
  assert.equal(await state(open), "filled");
  assert.deepEqual(await visibleOffers(observer), []);
  await assert.rejects(rpc(observer, `job_detail(${q(open.job)})`), /42501/);
  assert.equal((await rpc(peer, `job_detail(${q(open.job)})`)).id, open.job);
  assert.deepEqual(
    await assignedCalendar(fullAssignment.claim_id),
    fullCalendar,
  );
  // An author who teaches the course has no reason to receive their own
  // announcement. That notification rule must not hide a valid assignment.
  const own = await createDraft("Zero fee course", "2062-06-01T10:00Z");
  await sql(`
    update public.profiles set active=false where id in (${q(fixed)},${q(observer)});
    update public.jobs set created_by=${q(peer)} where id=${q(own.job)};
    insert into public.personal_events(user_id,title,starts_at,ends_at)
      values (${q(peer)},'Conflicting second day','2062-06-02T10:30Z','2062-06-02T11:00Z');
  `);
  await actor(
    admin,
    `select public.set_job_commission(${q(own.job)},5500,5500,100)`,
  );
  assert.equal((await preview(admin, own)).eligible, false);
  await sql(`delete from public.personal_events where user_id=${q(peer)}`);
  assert.equal(
    await sql(
      `select count(*) from private.matching_job_lecturers(${q(own.job)})`,
    ),
    "0",
  );
  assert.equal((await preview(admin, own)).eligible, true);
  // Subject hints are useful for notifications but are not a takeover gate.
  const topic = randomUUID();
  await sql(`insert into public.topics(id,kind,label_de,label_en) values(${q(topic)},'topic','Testthema','Test topic');
    insert into public.job_requirements(job_id,topic_id) values(${q(own.job)},${q(topic)})`);
  assert.equal(
    await sql(`select private.job_subject_matches(${q(own.job)},${q(peer)})`),
    "f",
  );
  assert.equal((await preview(admin, own)).eligible, true);
  await sql(
    `update public.documents set deleted_at=now() where owner_id=${q(peer)} and kind='cv'`,
  );
  assert.equal((await preview(admin, own)).eligible, false);
  await sql(
    `update public.documents set deleted_at=null where owner_id=${q(peer)} and kind='cv'`,
  );
  assert.equal((await preview(admin, own)).eligible, true);
  await publish(admin, own, await version(own));
  const terms = await rpc(peer, `job_detail(${q(own.job)})`);
  const result = await rpc(
    peer,
    `claim_job(${q(own.job)},${q(randomUUID())},${terms.terms_version})`,
  );
  assert.equal(result.status, "confirmed");
  assert.equal(Number((await claimSnapshot(result.claim_id)).total_amount), 0);
  assert.equal(
    Number(
      await sql(
        `select platform_total_amount from private.claim_revenue_ledger where claim_id=${q(result.claim_id)}`,
      ),
    ),
    5500,
  );
  console.log(
    "PASS Preview checks all dates and CV, includes the author and permits a zero personal fee",
  );
  console.log(
    "PASS staffed publication, staff scopes, retained calendars and single-lecturer claims",
  );
});
