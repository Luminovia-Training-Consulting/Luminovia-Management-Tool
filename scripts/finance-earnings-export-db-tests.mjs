/** Prove complete earnings exports under real PostgreSQL roles with fictional data only. */
import { compareEarnings } from "./testing/earnings-http-fixture.mjs";
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

async function verifyEarnings({ sql, actor, database, upgradeToLatest }) {
  const [owner, other, staff, company] = Array.from({ length: 4 }, randomUUID);
  await sql(`
    insert into auth.users(id,email) values
      ${[owner, other, staff, company].map((id) => `(${q(id)},${q(id + "@example.invalid")})`).join(",")};
    insert into public.user_roles(user_id,role) values
      (${q(owner)},'lecturer'),(${q(other)},'lecturer'),(${q(staff)},'admin'),(${q(company)},'client');
    update public.profiles set display_name='Fictional export lecturer' where id=${q(owner)};
    with fixtures as materialized (
      select seq, gen_random_uuid() job, gen_random_uuid() claim, gen_random_uuid() request
      from generate_series(1,1202) seq
    ), jobs as (
      insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
      select job, 'Fictional export assignment '||seq, 'Fictional export customer',
        'online','filled',120.09,120.09,'CHF','fixed_total','Fictional accepted terms'
      from fixtures returning id
    )
    insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,
      amount,total_amount,currency,rate_unit,terms,terms_version,created_at)
    select fixtures.claim,jobs.id,
      case when fixtures.seq=1202 then ${q(other)}::uuid else ${q(owner)}::uuid end,
      fixtures.request,'cancelled',120.09,120.09,'CHF','fixed_total','Fictional accepted terms',1,
      '2026-11-15T14:30:00Z'::timestamptz + fixtures.seq * interval '1 second'
    from fixtures join jobs on jobs.id=fixtures.job;
  `);

  const read = (who, all = false) =>
    actor(who, `select public.finance_earnings_export(${all})`).then(
      JSON.parse,
    );
  const snapshot = (who, all = false, claim = null) =>
    actor(
      who,
      `select public.finance_earnings_snapshot(${all}, ${claim ? q(claim) : "null"})`,
    ).then(JSON.parse);
  const old = JSON.parse(
    await actor(
      owner,
      `select jsonb_agg(to_jsonb(row) - 'ordinality'
    order by row.ordinality)
    from public.finance_earnings(false) with ordinality row`,
    ),
  );
  if (upgradeToLatest) {
    await upgradeToLatest();
    assert.deepEqual(await snapshot(owner), old);
  }
  const owned = await read(owner);
  assert.deepEqual(await snapshot(owner), old);
  assert.deepEqual(await snapshot(owner, false, old.at(-1).claim_id), [
    old.at(-1),
  ]);
  assert.deepEqual(await snapshot(other, false, old.at(-1).claim_id), []);
  assert.deepEqual(await snapshot(staff, true, old.at(-1).claim_id), [
    { ...old.at(-1), customer_name: "Fictional export customer" },
  ]);
  assert.equal((await snapshot(staff, true)).length, 1202);
  await assert.rejects(snapshot(owner, true, old.at(-1).claim_id), /42501/);
  await assert.rejects(snapshot(company, false, old.at(-1).claim_id), /42501/);
  assert.equal(owned.length, 1201);
  assert.equal(owned[0].title, "Fictional export assignment 1201");
  assert.equal(owned.at(-1).title, "Fictional export assignment 1");
  assert.equal(owned[0].total_amount, "120.09");
  assert.equal(owned[0].currency, "CHF");
  assert.equal(owned[0].stage, "review");
  assert.equal(owned[0].starts_at, null);
  const compact = ({
    title,
    lecturer_name,
    customer_name,
    starts_at,
    total_amount,
    currency,
    stage,
  }) => ({
    title,
    lecturer_name,
    customer_name,
    starts_at,
    total_amount: String(total_amount),
    currency,
    stage,
  });
  assert.deepEqual(owned, old.map(compact));
  assert.deepEqual(await read(staff), []);
  assert.equal((await read(staff, true)).length, 1202);
  assert.deepEqual(
    (await read(other)).map(({ title }) => title),
    ["Fictional export assignment 1202"],
  );
  await assert.rejects(read(owner, true), /42501/);
  await assert.rejects(read(company), /42501/);
  const commissionSnapshot = (who, organisation = null) =>
    actor(
      who,
      `select public.commission_report_snapshot(${organisation ? q(organisation) : "null"})`,
    ).then(JSON.parse);
  const legacyCommission = JSON.parse(
    await actor(
      staff,
      `
    select jsonb_agg(row order by row.job_id,row.claim_id)
    from public.commission_report(null) row
  `,
    ),
  );
  assert.equal(legacyCommission.length, 1202);
  assert.deepEqual(await commissionSnapshot(staff), legacyCommission);
  assert.deepEqual(await commissionSnapshot(staff, randomUUID()), []);
  await assert.rejects(commissionSnapshot(owner), /42501/);
  if (process.env.PORTAL_INVOICE_HTTP_PROBE)
    await compareEarnings({
      database,
      sql,
      actor,
      owner,
      other,
      staff,
      company,
      old,
      owned,
      read,
      snapshot,
    });
  await sql(`update public.profiles set active=false where id=${q(staff)}`);
  await assert.rejects(read(staff, true), /42501/);
  await assert.rejects(snapshot(staff, true, old.at(-1).claim_id), /42501/);
  await assert.rejects(commissionSnapshot(staff), /42501/);
  assert.equal(
    await sql(`select proretset or has_function_privilege(
    'anon','public.finance_earnings_export(boolean)','execute'
  ) from pg_proc where oid='public.finance_earnings_export(boolean)'::regprocedure`),
    "f",
  );
  assert.equal(
    await sql(`select proretset or has_function_privilege(
    'anon','public.finance_earnings_snapshot(boolean,uuid)','execute'
  ) from pg_proc where oid='public.finance_earnings_snapshot(boolean,uuid)'::regprocedure`),
    "f",
  );

  const previousBytes = Buffer.byteLength(JSON.stringify(old));
  const exportBytes = Buffer.byteLength(JSON.stringify(owned));
  assert.ok(exportBytes * 2 < previousBytes);
  console.log(
    `PASS ${owned.length} complete ordered earnings, exact original amounts, personal/staff isolation, revoked access, scalar response; compact ${exportBytes} bytes versus ${previousBytes} legacy bytes`,
  );
}
await withTestDatabase(
  "finance_earnings_export",
  verifyEarnings,
  process.argv.includes("--from-kvm-baseline")
    ? { migrationsThrough: "20261213161000" }
    : undefined,
);
