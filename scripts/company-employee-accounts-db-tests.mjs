/** Native company membership and account authority checks, using a disposable SQL database. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("company_employee_accounts", async ({ sql, actor }) => {
  const [
    admin,
    manager,
    first,
    second,
    elevated,
    foreign,
    removed,
    wrongRole,
    company,
    otherCompany,
  ] = Array.from({ length: 10 }, randomUUID);
  const people = [
    admin,
    manager,
    first,
    second,
    elevated,
    foreign,
    removed,
    wrongRole,
  ];
  const roles = [
    [admin, "admin"],
    [manager, "management"],
    [first, "client"],
    [second, "client"],
    [elevated, "admin"],
    [elevated, "client"],
    [foreign, "client"],
    [removed, "client"],
    [wrongRole, "lecturer"],
  ];
  await sql(`insert into auth.users(id,email) values
    ${people.map((id) => `(${q(id)},${q(`${id}@example.invalid`)})`).join(",")};
    insert into public.user_roles(user_id,role) values ${roles.map(([id, role]) => `(${q(id)},${q(role)})`).join(",")};
    update public.profiles set display_name = 'Fictional employee' where id in (${people.map(q).join(",")});
    insert into public.organisations(id,name) values (${q(company)},'Fictional company'),(${q(otherCompany)},'Other fictional company');
    insert into public.client_organisation_memberships(user_id,organisation_id,created_at,removed_at) values
      (${q(elevated)},${q(company)},'2006-01-03T08:00:00Z',null),
      (${q(foreign)},${q(otherCompany)},'2006-01-03T08:00:00Z',null),
      (${q(removed)},${q(company)},'2006-01-03T08:00:00Z',now()),
      (${q(wrongRole)},${q(company)},'2006-01-03T08:00:00Z',null);`);
  const list = async (
    who,
    org = company,
    at = "null",
    id = "null",
    limit = 25,
  ) =>
    JSON.parse(
      await actor(
        who,
        `select public.company_employee_accounts(${q(org)},${at},${id},${limit})`,
      ),
    );
  const membership = (who, user, org, remove) =>
    actor(
      who,
      `select public.manage_client_organisation(${q(user)},${q(org)},${remove})`,
    );
  const ownMembership = (who, org) =>
    actor(
      who,
      `select count(*) from public.client_organisation_memberships where user_id=${q(who)} and organisation_id=${q(org)} and removed_at is null`,
    );

  await membership(admin, first, company, false);
  await membership(admin, second, company, false);
  await membership(admin, first, otherCompany, false);
  await sql(`update public.profiles set active = false where id=${q(second)};`);
  const employees = await list(admin);
  assert.deepEqual(
    new Set(employees.items.map(({ id }) => id)),
    new Set([first, second, elevated]),
  );
  assert.equal(
    employees.items.find(({ id }) => id === first).email,
    `${first}@example.invalid`,
  );
  assert.equal(employees.items.find(({ id }) => id === second).active, false);
  assert.equal(
    employees.items.find(({ id }) => id === elevated).can_manage,
    true,
  );
  assert.equal(employees.items.find(({ id }) => id === first).can_manage, true);
  assert.deepEqual(
    new Set((await list(admin, otherCompany)).items.map(({ id }) => id)),
    new Set([first, foreign]),
  );
  assert.equal(await ownMembership(first, company), "1");
  const page = await list(admin, company, "null", "null", 1);
  const boundary = page.items[0];
  const remaining = await list(
    admin,
    company,
    q(boundary.added_at),
    q(boundary.id),
  );
  assert.equal(page.has_more, true);
  assert.equal(remaining.has_more, false);
  assert.deepEqual([...page.items, ...remaining.items], employees.items);
  await assert.rejects(list(admin, company, q(boundary.added_at)), /22023/);
  await assert.rejects(list(admin, randomUUID()), /42501/);
  console.log(
    "PASS distinct employees, explicit target authority, company scope and cursor pages",
  );

  await assert.rejects(list(first), /42501/);
  await assert.rejects(list(foreign), /42501/);
  await assert.rejects(membership(first, foreign, company, false), /42501/);
  await assert.rejects(membership(manager, elevated, company, true), /42501/);
  await membership(admin, elevated, company, true);
  assert.equal(await ownMembership(elevated, company), "0");
  await sql(
    "delete from public.role_permissions where role='management' and permission='users.manage'",
  );
  await assert.rejects(list(manager), /42501/);
  assert.equal(
    await sql(
      "select has_function_privilege('anon','public.company_employee_accounts(uuid,timestamptz,uuid,integer)','execute')",
    ),
    "f",
  );
  console.log(
    "PASS no company self-service, elevated-account protection and missing-grant denial",
  );

  await membership(admin, first, company, true);
  assert.equal(await ownMembership(first, company), "0");
  assert.equal(await ownMembership(first, otherCompany), "1");
  assert.deepEqual(
    (await list(admin)).items.map(({ id }) => id).sort(),
    [second],
  );
  assert.equal(
    await sql(`select active from public.profiles where id=${q(first)}`),
    "t",
  );
  assert.equal(
    await sql(`select role from public.user_roles where user_id=${q(first)}`),
    "client",
  );
  console.log(
    "PASS revocation removes only the chosen company membership and keeps the separate login",
  );
});
