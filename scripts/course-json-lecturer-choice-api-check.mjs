/** Check the names-only JSON lecturer picker through real isolated Auth and REST. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { withApiFixture } from "./testing/api.mjs";
import { quoteSql as q } from "./testing/database.mjs";
import { assertLmsResponse as assertRpcResponse } from "./testing/premium-lms-contract.mjs";

await withApiFixture(async ({ actor, service, sql, defer, checked, suffix }) => {
  const admin = await actor("json-picker-admin", "admin");
  const manager = await actor("json-picker-management", "management");
  const contact = await actor("json-picker-client", "client");
  const first = await actor("json-picker-active", "lecturer");
  const second = await actor("json-picker-senior", "senior_lecturer");
  const suspended = await actor("json-picker-suspended", "lecturer");
  const [company, other] = Array.from({ length: 2 }, randomUUID);
  const displayName = `Fictional JSON picker ${suffix}`;
  defer(() => sql(`
    delete from public.client_organisation_memberships where user_id=${q(contact.id)};
    delete from public.organisations where id in (${q(company)},${q(other)});
  `));
  await sql(`
    insert into public.organisations(id,name) values
      (${q(company)},'Fictional REST picker company'),(${q(other)},'Fictional REST picker second company');
    insert into public.client_organisation_memberships(user_id,organisation_id)
      values (${q(contact.id)},${q(company)});
    update public.profiles set display_name=${q(displayName)}
      where id in (${[first, second, suspended, contact].map(({ id }) => q(id)).join(",")});
    update public.profiles set active=false where id=${q(suspended.id)};
    insert into private.company_lecturer_blocks(organisation_id,lecturer_id,blocked,version)
      values (${q(other)},${q(second.id)},true,1);
  `);

  const name = "course_json_marketplace_lecturer_candidates";
  const params = { p_organisation_ids: [company], p_search: suffix, p_limit: 30 };
  const expected = [first.id, second.id]
    .sort()
    .map((id) => ({ id, display_name: displayName }));
  const results = await checked(admin.client.rpc(name, params));
  assertRpcResponse(name, results);
  assert.deepEqual(results, expected);
  assert.deepEqual(
    await checked(manager.client.rpc(name, { ...params, p_organisation_ids: [company, other] })),
    [{ id: first.id, display_name: displayName }],
  );
  assert.deepEqual(
    await checked(admin.client.rpc(name, { ...params, p_limit: 1 })),
    expected.slice(0, 1),
  );
  assert.equal(
    (await admin.client.rpc(name, { ...params, p_limit: 51 })).error?.code,
    "22023",
  );
  assert.equal((await admin.client.rpc(name, { p_search: suffix }, { get: true })).error?.code, "PT405");
  assert.equal((await contact.client.rpc(name, params)).error?.code, "42501");
  assert.equal((await first.client.rpc(name, params)).error?.code, "42501");
  assert.equal((await suspended.client.rpc(name, params)).error?.code, "42501");
  assert.equal((await service.rpc(name, params)).error?.code, "42501");
  console.log("PASS real Auth/REST marketplace JSON lecturer selection is bounded, scoped and names-only.");
});
