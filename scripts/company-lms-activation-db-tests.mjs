/** Verify delegated activation independently from entitlement and retained Standard access. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { withTestDatabase, quoteSql as q } from "./testing/database.mjs";

await withTestDatabase("company_lms_activation", async ({ sql, actor }) => {
  const org = randomUUID(), other = randomUUID();
  const admin = randomUUID(), management = randomUUID(), client = randomUUID(), participant = randomUUID();
  for (const [id, role] of [[admin,"admin"],[management,"management"],[client,"client"],[participant,"participant"]]) {
    await sql(`insert into auth.users(id,email) values (${q(id)},${q(id+'@example.invalid')});
       insert into public.user_roles(user_id,role) values (${q(id)},${q(role)})`);
  }
  await sql(`insert into public.organisations(id,name) values (${q(org)},'Example training'),(${q(other)},'Other company');
    insert into public.client_organisation_memberships(user_id,organisation_id) values (${q(client)},${q(org)})`);
  const read = async (id, orgId = org) => JSON.parse(await actor(id,`select public.company_lms_activation(${q(orgId)})`));
  const set = async (id,field,enabled,version,orgId = org) => JSON.parse(await actor(id,
    `select public.set_company_lms_activation(${q(orgId)},${q(field)},${enabled},${version})`));
  assert.deepEqual(await read(client),{ entitled:false,active:false,delegated:false,can_delegate:false,version:0 });
  for (const denied of [() => read(client,other), () => read(participant), () => set(client,"delegation",true,0),
    () => set(client,"activation",true,0,other)]) await assert.rejects(denied,/42501/);
  assert.equal((await set(management,"delegation",true,0)).version,1);
  await assert.rejects(() => set(client,"activation",true,1),/42501/);
  await actor(admin,`select public.set_company_premium(${q(org)},true,1,${q(randomUUID())})`);
  assert.equal((await read(client)).active,true);
  assert.equal((await set(client,"activation",false,2)).active,false);
  assert.equal(await sql(`select private.company_premium_enabled(${q(org)})`),"f");
  await assert.rejects(() => set(client,"activation",true,2),/40001/);
  assert.equal((await set(client,"activation",true,3)).active,true);
  assert.equal(await sql(`select private.company_premium_enabled(${q(org)})`),"t");
  await set(admin,"delegation",false,4);
  await assert.rejects(() => set(client,"activation",false,5),/42501/);
  assert.equal((await set(management,"activation",false,5)).entitled,true);
  assert.equal(await sql(`select count(*) from public.audit_events where actor_id=${q(client)} and action='company.lms_activation' and resource_id=${q(org)}`),"2");
  await sql(`update public.client_organisation_memberships set removed_at=now() where user_id=${q(client)}`);
  await assert.rejects(() => read(client),/42501/);
  await sql(`update public.organisations set archived_at=now() where id=${q(org)}`);
  await assert.rejects(() => set(admin,"activation",true,6),/42501/);
  console.log("PASS company LMS grants, self-service, scope, revision, archive, removal and audit");
});
