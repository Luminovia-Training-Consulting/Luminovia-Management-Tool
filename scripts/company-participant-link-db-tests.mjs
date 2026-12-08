/** Exercise actual company link request/consent RPCs against migrated PostgreSQL. */
import assert from "node:assert/strict";
import { assertLmsResponse } from "./testing/premium-lms-contract.mjs";
import { createHash, randomUUID } from "node:crypto";
import { setTimeout as wait } from "node:timers/promises";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("company_participant_link", async ({ sql, actor }) => {
  const [admin, company, outsider, learner, stranger, staff, org, foreign] =
    Array.from({ length: 8 }, randomUUID);
  const identities = [admin, company, outsider, learner, stranger, staff];
  const roles = [
    "admin",
    "client",
    "client",
    "participant",
    "participant",
    "lecturer",
  ];
  await sql(`insert into auth.users(id,email,email_confirmed_at)
    values ${identities.map((id) => `(${q(id)},${q(id + "@example.invalid")},now())`).join(",")};
    insert into public.user_roles(user_id,role)
    values ${identities.map((id, index) => `(${q(id)},${q(roles[index])})`).join(",")};
    insert into public.organisations(id,name) values
      (${q(org)},'Fictional participant link company'),(${q(foreign)},'Fictional unrelated company');
    insert into public.client_organisation_memberships(user_id,organisation_id)
    values(${q(company)},${q(org)}),(${q(outsider)},${q(foreign)});`);

  const call = async (who, expression) =>
    JSON.parse(await actor(who, `select ${expression}`));
  const luminoviaId = (id) =>
    sql(`select luminovia_user_id from public.profiles where id=${q(id)}`);
  const learnerId = await luminoviaId(learner);
  const wrongId = await luminoviaId(staff);
  const request = (who, target, key, organisation = org) =>
    call(
      who,
      `public.request_company_participant_link(${q(organisation)},${q(target)},${q(key)})`,
    );
  const accept = (who, version, key, organisation = org) =>
    call(
      who,
      `public.accept_company_participant_invitation(${q(organisation)},${version},${q(key)})`,
    );
  const history = async (who, organisation = org, limit = 25, cursor) => {
    const result = await call(
      who,
      `public.company_participant_history(${q(organisation)},${cursor ? q(cursor.occurred_at) : "null"},${cursor ? q(cursor.id) : "null"},${limit})`,
    );
    assertLmsResponse("company_participant_history", result);
    return result;
  };
  const key = randomUUID();
  const consentKey = randomUUID();

  await assert.rejects(request(outsider, learnerId, key), /42501/);
  await assert.rejects(history(outsider), /42501/);
  await assert.rejects(history(learner), /42501/);
  await assert.rejects(history(company, org, 101), /22023/);
  await assert.rejects(
    history(company, org, 2, { occurred_at: "infinity", id: randomUUID() }),
    /22023/,
  );
  await assert.rejects(
    call(company, `public.company_participant_history(${q(org)},now())`),
    /22023/,
  );
  assert.deepEqual(await history(company), { items: [], has_more: false });

  const expected = { status: "request_submitted" };
  assert.deepEqual(await request(company, learnerId, key), expected);
  assert.deepEqual(await request(company, learnerId, key), expected);
  await assert.rejects(request(company, wrongId, key), /40001/);
  assert.deepEqual(await request(company, wrongId, randomUUID()), expected);
  assert.deepEqual(
    await request(company, "INVALID-NOT-A-USER", randomUUID()),
    expected,
  );
  assert.equal(
    await sql(
      `select count(*) from private.company_participant_memberships where organisation_id=${q(org)}`,
    ),
    "1",
  );
  const firstPage = await history(company, org, 2);
  assert.equal(firstPage.has_more, true);
  const oldestPage = await history(company, org, 2, firstPage.items.at(-1));
  assert.equal(oldestPage.has_more, false);
  const allRequests = [...firstPage.items, ...oldestPage.items];
  assert.equal(new Set(allRequests.map(({ id }) => id)).size, 3);
  assert.deepEqual(
    allRequests.map(({ kind }) => kind),
    Array(3).fill("user_id_link_requested"),
  );

  // A rejected or duplicate dispatch remains an opaque company request.
  for (const email of [
    learner + "@example.invalid",
    "new-learner@example.invalid",
  ]) {
    await call(
      company,
      `public.reserve_company_participant_invitation(${q(org)},${q(email)},'Fictional recipient',${q(randomUUID())})`,
    );
  }
  const emails = (await history(company)).items.filter(
    ({ kind }) => kind === "email_invite_requested",
  );
  assert.equal(emails.length, 2);
  assert.ok(!JSON.stringify(emails).includes("@example.invalid"));
  assert.deepEqual(
    await request(company, await luminoviaId(stranger), randomUUID()),
    expected,
  );
  await call(
    company,
    `public.remove_company_participant(${q(org)},${q(stranger)},1,${q(randomUUID())})`,
  );
  assert.equal(
    (await history(company)).items.some(
      ({ kind }) => kind === "association_removed",
    ),
    false,
  );
  assert.equal(
    await sql(
      `select count(*) from private.company_participant_link_requests where requested_by=${q(company)} and request_id=${q(key)}`,
    ),
    "1",
  );

  const invitations = await call(
    learner,
    "public.my_company_participant_invitations()",
  );
  assertLmsResponse("my_company_participant_invitations", invitations);
  assert.equal(invitations.length, 1);
  assert.equal(invitations[0].organisation_id, org);
  assert.equal(invitations[0].source, "luminovia_user_id");
  assert.deepEqual(
    await call(stranger, "public.my_company_participant_invitations()"),
    [],
  );
  await assert.rejects(
    accept(stranger, invitations[0].version, consentKey),
    /42501/,
  );
  await assert.rejects(
    accept(learner, invitations[0].version + 1, consentKey),
    /40001/,
  );
  const accepted = { status: "accepted", organisation_id: org, version: 2 };
  const verifiedAcceptance = await accept(
    learner,
    invitations[0].version,
    consentKey,
  );
  assertLmsResponse(
    "accept_company_participant_invitation",
    verifiedAcceptance,
  );
  assert.deepEqual(verifiedAcceptance, accepted);
  assert.equal(
    (await history(company)).items.filter(
      ({ kind }) => kind === "association_confirmed",
    ).length,
    1,
  );
  assert.deepEqual(
    await accept(learner, invitations[0].version, consentKey),
    accepted,
  );
  assert.deepEqual(await request(company, learnerId, key), expected);
  assert.deepEqual(
    await call(learner, "public.my_company_participant_invitations()"),
    [],
  );
  assert.equal(
    await sql(
      `select string_agg(role,',') from public.user_roles where user_id=${q(learner)}`,
    ),
    "participant",
  );
  assert.equal(
    await sql(
      `select count(*) from private.company_participant_memberships where organisation_id=${q(foreign)}`,
    ),
    "0",
  );
  assert.equal(
    await sql(
      "select has_function_privilege('authenticated','private.reserve_company_participant_link(uuid,text,uuid)','execute')",
    ),
    "f",
  );
  const [template, run, foreignRun] = Array.from({ length: 3 }, randomUUID);
  await sql(`insert into public.course_templates(id,title)
    values(${q(template)},'Fictional scoped enrolment');
    insert into public.course_runs(id,organisation_id,template_id)
    values(${q(run)},${q(org)},${q(template)}),(${q(foreignRun)},${q(foreign)},${q(template)});
    insert into public.course_sessions(course_run_id,starts_at,ends_at)
    values(${q(run)},now()+interval '12 days',now()+interval '13 days');`);
  const candidates = (who, courseId, search = "") =>
    call(
      who,
      `public.course_enrolment_candidates(${q(courseId)},${q(search)})`,
    );
  const found = await candidates(company, run, learnerId.toLowerCase());
  assertLmsResponse("course_enrolment_candidates", found);
  assert.deepEqual(
    found.map(({ user_id }) => user_id),
    [learner],
  );
  assert.deepEqual(await candidates(company, run, "%"), []);
  await assert.rejects(candidates(outsider, run), /42501/);
  await assert.rejects(candidates(learner, run), /42501/);
  await assert.rejects(candidates(company, foreignRun), /42501/);
  await actor(
    company,
    `select public.manage_course_enrolment(${q(run)},${q(learner)},'enrolled')`,
  );
  assert.deepEqual(await candidates(company, run), []);
  const eligible = await call(
    learner,
    `public.course_withdrawal_window(${q(run)})`,
  );
  assertLmsResponse("course_withdrawal_window", eligible);
  assert.equal(eligible.can_withdraw, true);
  assert.equal(
    await actor(
      learner,
      `set local request.path='/rpc/course_withdrawal_window';select public.require_portal_access() is null`,
    ),
    "f",
  );
  await assert.rejects(
    call(company, `public.course_withdrawal_window(${q(run)})`),
    /42501/,
  );
  await assert.rejects(
    call(stranger, `public.course_withdrawal_window(${q(run)})`),
    /42501/,
  );
  await sql(`update public.course_sessions set starts_at=now()+interval '6 days',ends_at=now()+interval '7 days'
    where course_run_id=${q(run)}`);
  assert.equal(
    (await call(learner, `public.course_withdrawal_window(${q(run)})`))
      .can_withdraw,
    false,
  );
  await assert.rejects(
    actor(learner, `select public.cancel_own_course_enrolment(${q(run)})`),
    /22023/,
  );
  await sql(`update public.course_sessions set starts_at=now()+interval '12 days',ends_at=now()+interval '13 days'
    where course_run_id=${q(run)}`);
  await actor(learner, `select public.cancel_own_course_enrolment(${q(run)})`);
  assert.deepEqual(
    (await candidates(company, run)).map(({ user_id }) => user_id),
    [learner],
  );
  assert.equal(
    (await call(company, `public.course_enrolments(${q(run)})`))[0].status,
    "removed",
  );
  await assert.rejects(
    call(learner, `public.course_withdrawal_window(${q(run)})`),
    /42501/,
  );
  console.log(
    "PASS scoped course candidates, own withdrawal window and committed future cancellation",
  );

  // The integration requires Premium in the internal edition.
  await call(admin, `public.set_company_premium(${q(org)},true,0,${q(randomUUID())})`);
  const [manualRun, integrationRun] = Array.from({ length: 2 }, randomUUID);
  await sql(`insert into public.course_runs(id,organisation_id,template_id,published) values
    (${q(manualRun)},${q(org)},${q(template)},true),(${q(integrationRun)},${q(org)},${q(template)},true);`);
  const integrationKey = await call(
    admin,
    `public.issue_scoped_company_integration_key(${q(org)},'Fictional enrolment',now()+interval '1 day',null,null,'enrolments.write')`,
  );
  const digest = createHash("sha256")
    .update(integrationKey.credential.split("_")[2])
    .digest("hex");
  const [removalTag, manualTag, integrationTag] = Array.from(
    { length: 3 },
    randomUUID,
  );
  const removal = actor(
    company,
    `set local application_name=${q(removalTag)};
    select public.remove_company_participant(${q(org)},${q(learner)},2,${q(randomUUID())});
    reset role;
    do $barrier$ declare deadline timestamptz := clock_timestamp()+interval '10 seconds'; begin loop
      perform pg_stat_clear_snapshot();
      exit when (select count(*) from pg_stat_activity where datname=current_database()
        and application_name in (${q(manualTag)},${q(integrationTag)}) and wait_event_type='Lock')=2;
      if clock_timestamp()>deadline then raise exception 'Both enrolment callers must wait for company removal'; end if;
      perform pg_sleep(0.03);
    end loop; end;$barrier$`,
  ).then(JSON.parse).catch((error) => error);
  const readinessDeadline = Date.now() + 5_000;
  while (await sql(`select exists(select 1 from pg_stat_activity where datname=current_database()
    and application_name=${q(removalTag)} and wait_event='PgSleep')`) !== "t") {
    assert.ok(
      Date.now() < readinessDeadline,
      "Company removal did not reach its transaction barrier",
    );
    await wait(25);
  }
  const [manualEnrolment, integrationEnrolment] = await Promise.allSettled([
    actor(company, `set local application_name=${q(manualTag)};set local statement_timeout='15s';
      select public.manage_course_enrolment(${q(manualRun)},${q(learner)},'enrolled')`),
    sql(`begin;set local application_name=${q(integrationTag)};set local statement_timeout='15s';set local role service_role;
      select public.integration_course_operation(${q(integrationKey.id)},${q(digest)},'enrol',${q(integrationRun)},${q(learnerId)});commit;`),
  ]);
  const removed = await removal;
  if (removed instanceof Error) throw removed;
  assert.equal(manualEnrolment.status, "rejected");
  assert.match(manualEnrolment.reason.message, /42501/);
  assert.equal(integrationEnrolment.status, "fulfilled");
  assert.deepEqual(JSON.parse(integrationEnrolment.value), {
    status: "not_found",
  });
  assert.equal(
    await sql(`select count(*) from public.course_enrolments
      where course_run_id in (${q(manualRun)},${q(integrationRun)}) and user_id=${q(learner)}`),
    "0",
  );
  assertLmsResponse("remove_company_participant", removed);
  assert.deepEqual(removed, {
    status: "removed",
    organisation_id: org,
    user_id: learner,
    version: 3,
  });
  await call(
    admin,
    `public.set_company_premium(${q(org)},false,1,${q(randomUUID())})`,
  );
  const recordedActions = (await history(company)).items.map(
    ({ kind }) => kind,
  );
  assert.equal(
    recordedActions.filter((kind) => kind === "course_enrolment_changed")
      .length,
    2,
  );
  assert.equal(
    recordedActions.filter((kind) => kind === "association_removed").length,
    1,
  );
  console.log(
    "PASS company link request, consent, retained history and concurrent enrolment after membership removal",
  );

  await call(
    admin,
    `public.set_company_premium(${q(foreign)},true,0,${q(randomUUID())})`,
  );
  await actor(
    admin,
    `select public.set_account_roles_with_organisation(${q(learner)},array['participant','lecturer','client'],${q(foreign)})`,
  );
  const mixed = await call(learner, "public.account_me()");
  assert.deepEqual(mixed.roles, ["client", "lecturer", "participant"]);
  assert.equal(
    (await call(learner, `public.course_workspace(${q(foreignRun)})`)).access
      .client,
    true,
  );
  await assert.rejects(
    call(learner, `public.course_workspace(${q(run)})`),
    /42501/,
  );
  assert.deepEqual(await request(company, learnerId, randomUUID()), expected);
  const mixedInvites = await call(
    learner,
    "public.my_company_participant_invitations()",
  );
  assert.equal(mixedInvites.length, 1);
  assert.equal(mixedInvites[0].organisation_id, org);
  await accept(learner, mixedInvites[0].version, randomUUID());
  await assert.rejects(
    call(learner, `public.course_workspace(${q(run)})`),
    /42501/,
  );
  await actor(
    company,
    `select public.manage_course_enrolment(${q(run)},${q(learner)},'enrolled')`,
  );
  const mixedCourse = (
    await call(learner, `public.course_workspace(${q(run)})`)
  ).access;
  assert.equal(mixedCourse.learner, true);
  assert.equal(mixedCourse.client, false);
  assert.equal(mixedCourse.teacher, false);
  assert.equal(
    (await call(learner, `public.course_withdrawal_window(${q(run)})`))
      .can_withdraw,
    true,
  );
  await actor(learner, `select public.cancel_own_course_enrolment(${q(run)})`);
  await assert.rejects(
    call(learner, `public.course_workspace(${q(run)})`),
    /42501/,
  );
  assert.equal(
    (await call(learner, `public.course_workspace(${q(foreignRun)})`)).access
      .client,
    true,
  );
  await actor(
    admin,
    `select public.set_account_roles(${q(learner)},array['lecturer','participant'])`,
  );
  await assert.rejects(
    call(learner, `public.course_workspace(${q(foreignRun)})`),
    /42501/,
  );
  assert.equal(
    (await call(learner, "public.account_me()")).roles.includes("lecturer"),
    true,
  );
  const membership = (
    await call(company, `public.company_participants(${q(org)})`)
  ).find(({ user_id }) => user_id === learner);
  await call(
    company,
    `public.set_company_participant_reference(${q(org)},${q(learner)},'Private fictional reference',${membership.version})`,
  );
  const beforeMove = await history(company);
  assert.ok(beforeMove.items.some(({ kind }) => kind === "reference_changed"));
  assert.ok(
    !JSON.stringify(beforeMove).includes("Private fictional reference"),
  );
  await sql(
    `update public.course_runs set organisation_id=${q(foreign)} where id=${q(run)}`,
  );
  assert.deepEqual(await history(company), beforeMove);
  assert.deepEqual(await history(outsider, foreign), {
    items: [],
    has_more: false,
  });

  // The same request ID is independently scoped to each company actor.
  const concurrentLearnerId = await luminoviaId(stranger);
  const concurrentKey = randomUUID();
  const ownLink = () => request(company, concurrentLearnerId, concurrentKey);
  const foreignLink = () =>
    request(outsider, concurrentLearnerId, concurrentKey, foreign);
  assert.deepEqual(
    await Promise.all([ownLink(), foreignLink(), ownLink(), foreignLink()]),
    [expected, expected, expected, expected],
  );
  assert.equal(
    await sql(`select count(*) from private.company_participant_link_requests
      where request_id=${q(concurrentKey)} and target_user_id=${q(stranger)}`),
    "2",
  );
  const concurrentInvitations = await call(
    stranger,
    "public.my_company_participant_invitations()",
  );
  assertLmsResponse(
    "my_company_participant_invitations",
    concurrentInvitations,
  );
  assert.deepEqual(
    concurrentInvitations.map(({ organisation_id }) => organisation_id).sort(),
    [org, foreign].sort(),
  );
  for (const [manager, scope] of [
    [company, org],
    [outsider, foreign],
  ]) {
    const rows = await call(
      manager,
      `public.company_participants(${q(scope)})`,
    );
    assert.ok(rows.every(({ user_id }) => user_id !== stranger));
  }
  const ownInvitation = concurrentInvitations.find(
    ({ organisation_id }) => organisation_id === org,
  );
  const concurrentConsent = () =>
    accept(stranger, ownInvitation.version, randomUUID());
  const outcomes = await Promise.allSettled([
    concurrentConsent(),
    concurrentConsent(),
  ]);
  assert.equal(
    outcomes.filter(({ status }) => status === "fulfilled").length,
    1,
  );
  const denied = outcomes.find(({ status }) => status === "rejected");
  assert.match(denied.reason.message, /42501/);
  const acceptedParticipants = await call(
    company,
    `public.company_participants(${q(org)})`,
  );
  assert.equal(
    acceptedParticipants.filter(({ user_id }) => user_id === stranger).length,
    1,
  );
  const remainingInvitations = await call(
    stranger,
    "public.my_company_participant_invitations()",
  );
  assert.deepEqual(
    remainingInvitations.map(({ organisation_id }) => organisation_id),
    [foreign],
  );
  assert.deepEqual(
    await call(outsider, `public.company_participants(${q(foreign)})`),
    [],
  );
  console.log(
    "PASS concurrent two-company links stay unique and require independent participant consent",
  );

  assert.ok((await history(company)).items.length > 0);
  await assert.rejects(history(outsider), /42501/);
  console.log(
    "PASS composable roles and bounded company history preserve opaque requests, prior consent and event-time organisation scope",
  );
});
