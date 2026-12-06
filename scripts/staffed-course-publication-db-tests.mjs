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

  const createDraft = async (label, start, capacity, originActor = null) => {
    const [run, job] = Array.from({ length: 2 }, randomUUID);
    await sql(`
      begin;
      ${originActor ? `select set_config('request.jwt.claims', ${q(JSON.stringify({ sub: originActor, role: "authenticated", aal: "aal1" }))}, true);` : ""}
      insert into public.course_runs(id,template_id,organisation_id,published) values
        (${q(run)},${q(template)},${q(company)},false);
      insert into public.course_sessions(course_run_id,starts_at,ends_at) values
        (${q(run)},${q(start)}::timestamptz,${q(start)}::timestamptz + interval '1 hour'),
        (${q(run)},${q(start)}::timestamptz + interval '1 day',${q(start)}::timestamptz + interval '1 day 1 hour');
      insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms,requires_contract,capacity,capacity_basis)
      values (${q(job)},${q(run)},${q(label)},'Fictional customer','online','draft',100,'EUR','fixed_total',100,'Fictional terms',true,${capacity},'per_position');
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
    1,
  );
  const partial = await createDraft(
    "Fictional partially staffed course",
    "2062-03-01T10:00Z",
    2,
  );
  const companyDraft = await createDraft(
    "Fictional company course needing content",
    "2062-04-01T10:00Z",
    2,
    companyUser,
  );
  assert.equal(
    await sql(
      `select creation_origin from public.course_runs where id=${q(companyDraft.run)}`,
    ),
    "company",
  );

  const fullAssignment = await assign(full);
  const partialAssignment = await assign(partial, admin);
  const companyAssignment = await assign(companyDraft);
  for (const assignment of [
    fullAssignment,
    partialAssignment,
    companyAssignment,
  ]) {
    assert.equal(assignment.status, "confirmed");
    assert.equal((await assignedCalendar(assignment.claim_id)).length, 2);
  }
  assert.deepEqual(await visibleOffers(), []);
  assert.equal(await state(full), "draft");
  assert.equal(await state(partial), "draft");
  assert.equal((await preview(manager, full)).fully_staffed, true);
  assert.equal((await preview(manager, partial)).fully_staffed, undefined);
  assert.equal((await preview(manager, companyDraft)).content_ready, false);

  const snapshots = await Promise.all(
    [fullAssignment, partialAssignment].map(async ({ claim_id }) => ({
      claim: await claimSnapshot(claim_id),
      calendar: await assignedCalendar(claim_id),
    })),
  );
  const fullVersion = await version(full);
  const partialVersion = await version(partial);
  const companyVersion = await version(companyDraft);
  await assert.rejects(publish(peer, full, fullVersion), /42501/);
  await assert.rejects(
    publish(manager, companyDraft, companyVersion),
    /company_offer_content_required/,
  );
  assert.equal(await state(companyDraft), "draft");
  await assert.rejects(
    publish(manager, partial, Number(partialVersion) - 1),
    /40001/,
  );

  const request = randomUUID();
  assert.equal(await publish(admin, full, fullVersion, request), full.job);
  assert.equal(await publish(admin, full, fullVersion, request), full.job);
  assert.equal(await publish(manager, partial, partialVersion), partial.job);
  assert.equal(await state(full), "filled");
  assert.equal(await state(partial), "published");
  assert.equal(
    await sql(
      `select count(*) from public.course_runs where id in (${q(full.run)},${q(partial.run)}) and published`,
    ),
    "0",
  );
  assert.deepEqual(await visibleOffers(), [partial.job]);
  await assert.rejects(rpc(peer, `job_detail(${q(full.job)})`), /42501/);
  assert.equal((await rpc(fixed, `job_detail(${q(full.job)})`)).id, full.job);
  assert.equal(
    await sql(
      `select count(*) from public.audit_events where resource_id=${q(full.job)} and action='job.lifecycle.published'`,
    ),
    "1",
  );

  for (const [index, { claim_id }] of [
    fullAssignment,
    partialAssignment,
  ].entries()) {
    assert.deepEqual(await claimSnapshot(claim_id), snapshots[index].claim);
    assert.deepEqual(
      await assignedCalendar(claim_id),
      snapshots[index].calendar,
    );
  }
  const peerDetails = await rpc(peer, `job_detail(${q(partial.job)})`);
  assert.equal(peerDetails.confirmed_count, 1);
  const peerClaim = await rpc(
    peer,
    `claim_job(${q(partial.job)},${q(randomUUID())},${peerDetails.terms_version})`,
  );
  assert.equal(peerClaim.status, "confirmed");
  assert.equal(await state(partial), "filled");
  assert.deepEqual(await visibleOffers(observer), []);
  await assert.rejects(rpc(observer, `job_detail(${q(partial.job)})`), /42501/);
  assert.equal(
    (await rpc(peer, `job_detail(${q(partial.job)})`)).id,
    partial.job,
  );
  assert.deepEqual(
    await assignedCalendar(partialAssignment.claim_id),
    snapshots[1].calendar,
  );
  console.log(
    "PASS staffed publication, staff scopes, retained calendars and exact remaining capacity",
  );
});
