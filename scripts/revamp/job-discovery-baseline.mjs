/** Measure one warm PostgreSQL discovery request using only fictional offers. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { withTestDatabase } from "../testing/database.mjs";
import { takeoverLecturerFixtures } from "../testing/takeover-fixtures.mjs";

const mode = process.argv[2];
if (
  process.argv.length !== 3 ||
  !["legacy", "card"].includes(mode) ||
  process.env.PORTAL_TEST_MODE !== "1" ||
  !/^supabase_db_luminovia-portal-test-[a-zA-Z0-9_-]+$/.test(
    process.env.PORTAL_DB_CONTAINER ?? "",
  ) ||
  !/^portal_test_template_[a-f0-9]{8}$/.test(
    process.env.PORTAL_TEST_DB_TEMPLATE ?? "",
  )
) {
  throw new Error(
    "Run job-discovery-baseline.mjs legacy|card with an owned isolated portal SQL test template.",
  );
}

const offerCount = 1057;
const warmup = 5;
const samples = 40;
const projection = mode === "card" ? "'card', " : "";
const query = `select public.job_discovery(${projection}'{"sort":"newest"}'::jsonb, null, 50)`;

await withTestDatabase("revamp_discovery_baseline", async ({ sql, actor }) => {
  const manager = randomUUID();
  const lecturer = randomUUID();
  await sql(`
    insert into auth.users(id,email)
      values ('${manager}','manager@example.invalid'),('${lecturer}','lecturer@example.invalid');
    insert into public.user_roles(user_id,role)
      values ('${manager}','admin'),('${lecturer}','lecturer');
  `);
  await takeoverLecturerFixtures(sql, [lecturer]);
  await sql(`
    insert into public.jobs(
      id,title,description,customer_name,delivery_type,status,amount,total_amount,
      currency,rate_unit,terms,requires_contract,created_at,created_by
    )
    select ('d7000000-0000-4000-8000-' || lpad(n::text,12,'0'))::uuid,
      'Discovery item ' || lpad(n::text,4,'0'), 'Fictional description', 'Fictional academy',
      'online', 'published', 25, 100, 'EUR', 'per_hour', 'Fictional terms', false,
      '2040-01-01T00:00:00Z', '${manager}'
    from generate_series(1,${offerCount}) n;
    insert into public.job_sessions(job_id,starts_at,ends_at)
      select id,'2060-01-01T23:30:00Z','2060-01-02T01:30:00Z' from public.jobs;
    analyze public.jobs;
    analyze public.job_sessions;
  `);

  const firstPage = JSON.parse(await actor(lecturer, query));
  assert.equal(firstPage.items.length, 50);
  assert.equal(firstPage.has_more, true);

  const plans = [];
  for (let index = 0; index < warmup + samples; index++) {
    const [measurement] = JSON.parse(
      await actor(lecturer, "explain (analyze, buffers, format json) " + query),
    );
    if (index >= warmup) plans.push(measurement);
  }
  const elapsed = plans
    .map((plan) => plan["Execution Time"])
    .sort((a, b) => a - b);
  const percentile = (fraction) =>
    elapsed[Math.ceil(elapsed.length * fraction) - 1];
  console.log(
    JSON.stringify(
      {
        mode,
        jobs: offerCount,
        sessions: offerCount,
        concurrency: 1,
        warmup,
        samples,
        query,
        plan: plans[0].Plan["Node Type"],
        firstSampleSharedBufferHits: plans[0].Plan["Shared Hit Blocks"],
        firstSampleSharedBufferReads: plans[0].Plan["Shared Read Blocks"],
        executionMs: {
          p50: percentile(0.5),
          p95: percentile(0.95),
          p99: percentile(0.99),
        },
      },
      null,
      2,
    ),
  );
});
