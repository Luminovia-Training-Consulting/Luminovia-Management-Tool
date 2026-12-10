/** Native UUID-scoped regression for direct, plan and token edits of open offer daily pricing. */
import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";
import { takeoverLecturerFixtures } from "./testing/takeover-fixtures.mjs";

await withTestDatabase("daily_platform_plan", async ({ sql, actor }) => {
  const [admin, manager, lecturer, org] = Array.from({ length: 4 }, () => randomUUID());
  await sql(`insert into auth.users(id,email_confirmed_at) values (${q(admin)},now()),(${q(manager)},now()),(${q(lecturer)},now());
    insert into public.user_roles(user_id,role) values (${q(admin)},'admin'),(${q(manager)},'management'),(${q(lecturer)},'lecturer');
    insert into public.organisations(id,name) values (${q(org)},'Fictional JSON pricing customer');`);
  await takeoverLecturerFixtures(sql, [lecturer]);
  const json = (value) => `${q(JSON.stringify(value))}::jsonb`;
  const native = (who, expression) => actor(who, `select ${expression}`);
  const read = (who, expression) => native(who, expression).then(JSON.parse);
  const create = (who, title) => native(who, `public.create_capacity_job(${json({
    title, description: "Fictional offer data", delivery_type: "online", time_zone: "Europe/Berlin",
    gross_amount: 333.33, gross_total_amount: 333.33, currency: "EUR", rate_unit: "fixed_total", status: "published",
    terms: "Fictional current terms", requires_contract: false, topic_ids: [], sessions: [
      { starts_at: "2042-06-07T08:00:00+02:00", ends_at: "2042-06-07T10:00:00+02:00" },
      { starts_at: "2042-06-08T23:30:00+02:00", ends_at: "2042-06-09T00:00:00+02:00" },
    ],
  })},1,${q(randomUUID())},${q(org)},40)`);
  const own = await create(manager, "Fictional owned offer");
  const other = await create(admin, "Fictional other offer");
  const field = "platform_share_per_teaching_day";
  const document = (operations) => ({ format: "luminovia.platform.plan", version: 1, operations });
  const plan = (who, operations, apply = false, request = randomUUID()) =>
    read(who, `public.platform_json_plan(${json(document(operations))},${q(request)},${apply})`);
  const readJob = (id) => [{ key: "read-price", kind: "job", action: "read", id }];
  const edit = (id, revision, values) => [{ key: "edit-price", kind: "job", action: "update", id, revision, values }];
  const snapshot = (who, id) => read(who, `public.job_direct_edit_snapshot(${q(id)})`);
  const split = (id) => sql(`select jsonb_build_array(gross_total_amount,lecturer_net_total_amount,
    platform_total_amount,platform_share_per_teaching_day) from private.job_commission_offers where job_id=${q(id)}`).then(JSON.parse);

  const first = (await plan(manager, readJob(own))).results[0];
  assert.equal(first.values[field], null);
  assert(first.editable.includes(field));
  assert(!first.editable.includes("gross_total_amount"));
  assert.equal(first.values.gross_total_amount, null);
  assert.equal((await snapshot(manager, other)).fields[field], undefined);
  const protectedJob = (await plan(manager, readJob(other))).results[0];
  assert(!protectedJob.editable.includes(field));
  await assert.rejects(plan(manager, edit(other, protectedJob.revision, { [field]: 50.13 }), true), /42501/);
  await assert.rejects(plan(lecturer, readJob(own)), /42501/);

  const operation = edit(own, first.revision, { [field]: 50.13, title: "Fictional daily offer" });
  assert.equal((await plan(manager, operation)).applied, false);
  assert.deepEqual(await split(own), [333.33, 200, 133.33, null]);
  const request = randomUUID();
  const applied = await plan(manager, operation, true, request);
  assert.equal(applied.applied, true);
  assert.deepEqual(await split(own), [333.33, 233.07, 100.26, 50.13]);
  assert.deepEqual(await plan(manager, operation, true, request), applied);
  await assert.rejects(plan(manager, operation, true), /PT409/);
  const audit = await sql(`select details from public.audit_events where actor_id=${q(manager)} and resource_id=${q(own)}
    and action='job.staff_direct_edit'`).then(JSON.parse);
  assert(audit.fields.includes(field));
  assert(!JSON.stringify(audit).includes("50.13"));
  const after = await snapshot(manager, own);
  assert.equal(after.fields.title, "Fictional daily offer");
  assert.equal(after.fields[field], 50.13);
  await assert.rejects(plan(manager, edit(own, String(after.version), { [field]: null }), true), /22023/);
  await assert.rejects(plan(manager, edit(own, String(after.version), { [field]: 50.131 }), true), /22023/);
  await assert.rejects(plan(manager, edit(own, String(after.version), { [field]: 51, gross_total_amount: 400 }), true), /42501/);
  const directRequest = randomUUID();
  const direct = (id, version, values, requestId = directRequest) => read(manager,
    `public.apply_job_direct_edit(${q(id)},${version},${q(requestId)},${json(values)},'Fictional approval reason')`);
  await direct(own, after.version, { [field]: 0 });
  assert.deepEqual(await split(own), [333.33, 333.33, 0, 0]);
  console.log("PASS Open offer snapshots and JSON plans enforce confidential ownership, exact cents, audit and native CAS");

  await native(admin, `public.set_account_api_access(${q(manager)},array['planning.read','planning.write'])`);
  const issued = await read(admin, `public.issue_account_api_token(${q(manager)},'Fictional scoped planner',array['planning.read','planning.write'],1)`);
  const hash = createHash("sha256").update(issued.credential.split("_")[2]).digest("hex");
  const dispatch = (operations, apply = false, requestId = randomUUID()) => sql(`begin;set local role service_role;
      select public.use_account_api_token(${q(issued.token.id)},${q(hash)},'token_planning_plan',
        ${json({ p_document: document(operations), p_request_id: requestId, p_apply: apply })});commit;`).then(JSON.parse);
  const machineRead = (await dispatch(readJob(own))).results[0];
  assert.equal(machineRead.values[field], 0);
  assert(machineRead.editable.includes(field));
  const machineEdit = edit(own, machineRead.revision, { [field]: 55.55 });
  const machineRequest = randomUUID();
  assert.equal((await dispatch(machineEdit, true, machineRequest)).applied, true);
  assert.deepEqual(await split(own), [333.33, 222.23, 111.10, 55.55]);
  await sql("delete from public.role_permissions where role='management' and permission='courses.pricing.manage'");
  assert.deepEqual(await dispatch(machineEdit, true, machineRequest), { error: "42501" });
  await assert.rejects(plan(manager, operation, true, request), /42501/);
  await assert.rejects(direct(own, after.version, { [field]: 0 }), /42501/);
  await sql("insert into public.role_permissions(role,permission) values('management','courses.pricing.manage')");
  console.log("PASS Scoped account tokens can update their authorized daily value and recheck live authority on receipt replay");

  const offer = await read(lecturer, `public.job_detail(${q(own)})`);
  assert.equal(offer.total_amount, 222.23);
  assert(!Object.hasOwn(offer, field));
  const claim = await read(lecturer, `public.claim_job(${q(own)},${q(randomUUID())},${offer.terms_version})`);
  assert.equal(claim.status, "confirmed");
  const ledger = () => sql(`select to_jsonb(entry) from private.claim_revenue_ledger entry where claim_id=${q(claim.claim_id)}`).then(JSON.parse);
  const before = await ledger();
  const locked = (await plan(admin, readJob(own))).results[0];
  assert(!Object.hasOwn(locked.values, field));
  assert(!locked.editable.includes(field));
  await assert.rejects(plan(admin, edit(own, locked.revision, { [field]: 55.56 }), true), /22023/);
  await assert.rejects(direct(own, Number(locked.revision), { [field]: 55.56 }, randomUUID()), /22023/);
  assert.deepEqual(await ledger(), before);
  console.log("PASS Already accepted assignments redact the editable daily field and preserve exact accepted ledger bytes");

  // Even an owner who still has scoped daily permission cannot replay the
  // receipt for a request that also changed a protected customer amount.
  const elevated = (await plan(admin, readJob(other))).results[0];
  const protectedEdit = edit(other, elevated.revision, { [field]: 50.13, gross_total_amount: 350 });
  const protectedRequest = randomUUID();
  assert.equal((await plan(admin, protectedEdit, true, protectedRequest)).applied, true);
  const spareAdmin = randomUUID();
  await sql(`insert into auth.users(id,email_confirmed_at) values (${q(spareAdmin)},now());
    insert into public.user_roles(user_id,role) values (${q(spareAdmin)},'admin'),(${q(admin)},'management');
    delete from public.user_roles where user_id=${q(admin)} and role='admin';`);
  assert.equal((await snapshot(admin, other)).fields[field], 50.13);
  await assert.rejects(plan(admin, protectedEdit, true, protectedRequest), /42501/);
  assert.deepEqual(await split(other), [350, 249.74, 100.26, 50.13]);
  console.log("PASS An owner cannot replay a mixed gross and daily change after losing the required gross capability");
});
