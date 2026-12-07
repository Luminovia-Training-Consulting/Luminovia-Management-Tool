/** Historical cover and multi-lecturer rows remain readable after closing the old workflows. */
import { takeoverLecturerFixtures } from "./testing/takeover-fixtures.mjs";
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { readFile } from "node:fs/promises";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";
assert.equal(process.env.PORTAL_TEST_MODE, "1");
assert.match(
  process.env.PORTAL_DB_CONTAINER ?? "",
  /^supabase_db_luminovia-portal-test-[a-f0-9]+$/,
);
const json = (value) => JSON.parse(value);
const sqlState = (state) => new RegExp("ERROR:\\s+" + state + ":");

await withTestDatabase("partial_replacement", async ({ sql, actor }) => {
  const manager = randomUUID(),
    owner = randomUUID(),
    target = randomUUID(),
    unrelated = randomUUID();
  const contract = randomUUID(),
    approval = randomUUID();
  const job = randomUUID(),
    claim = randomUUID(),
    alreadyPast = randomUUID();
  const selected = randomUUID(),
    remaining = randomUUID();
  const organisation = randomUUID(),
    template = randomUUID(),
    course = randomUUID(),
    selectedCourseSlot = randomUUID();
  const identities = [
    [manager, "management"],
    [owner, "lecturer"],
    [target, "lecturer"],
    [unrelated, "lecturer"],
  ];
  await sql(
    "insert into auth.users(id,email,email_confirmed_at) values " +
      identities
        .map(
          ([id]) => "(" + q(id) + "," + q(id + "@example.invalid") + ",now())",
        )
        .join(",") +
      "; insert into public.user_roles(user_id,role) values " +
      identities
        .map(([id, role]) => "(" + q(id) + "," + q(role) + ")")
        .join(",") +
      ` on conflict do nothing;
      insert into public.organisations(id,name) values (${q(organisation)},'Fictional cover customer');
      insert into public.course_templates(id,title) values (${q(template)},'Fictional cover curriculum');
      insert into public.course_runs(id,template_id,organisation_id,time_zone) values (${q(course)},${q(template)},${q(organisation)},'Europe/Berlin');` +
      "insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms) values (" +
      q(job) +
      "," +
      q(course) +
      ",'Fictional mixed date course','Fictional customer','online','filled',600.00,'EUR','fixed_total',600.00,'Fictional source contract terms');" +
      "insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version) values (" +
      q(claim) +
      "," +
      q(job) +
      "," +
      q(owner) +
      "," +
      q(randomUUID()) +
      ",600.00,'EUR','fixed_total',600.00,'Fictional source contract terms',1);",
  );
  await takeoverLecturerFixtures(sql, [target]);
  for (const [slot, courseSlot, days] of [
    [alreadyPast, randomUUID(), -1],
    [selected, selectedCourseSlot, 10],
    [remaining, randomUUID(), 12],
  ]) {
    const start = "now() + interval " + q(days + " days");
    await sql(
      `insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
      values (${q(courseSlot)},${q(course)},${start},${start} + interval '3 hours');` +
        `insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at)
          select ${q(slot)},${q(claim)},${q(owner)},starts_at,ends_at from public.course_sessions where id=${q(courseSlot)};` +
        "insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at) select " +
        q(job) +
        "," +
        q(courseSlot) +
        ",starts_at,ends_at from public.assignment_sessions where id=" +
        q(slot) +
        ";",
    );
  }
  const version = await sql(
    "select lifecycle_version from public.jobs where id=" + q(job),
  );
  const options = await actor(
    manager,
    "select public.partial_replacement_options(" + q(claim) + ")",
  ).then(json);
  assert.equal(options.currency, "EUR");
  assert.deepEqual(
    options.sessions.map((slot) => slot.id),
    [selected, remaining],
  );
  await assert.rejects(
    actor(owner, "select public.partial_replacement_options(" + q(claim) + ")"),
    sqlState("42501"),
  );

  const replace = (who, ids, key = randomUUID(), fee = "220.42") =>
    actor(
      who,
      "select public.replace_teaching_sessions(" +
        [
          q(claim),
          version,
          "array[" + ids.map(q).join(",") + "]::uuid[]",
          q(target),
          q(fee),
          q("Fictional reviewed cover agreement"),
          q("Fictional operational handover"),
          q(key),
        ].join(",") +
        ")",
    ).then(json);
  assert.equal((await replace(manager, [alreadyPast])).status, "unavailable");
  assert.equal((await replace(manager, [randomUUID()])).status, "unavailable");
  await assert.rejects(replace(owner, [selected]), sqlState("42501"));
  await sql(
    `insert into public.contracts(id,user_id,status,effective_from,version) values (${q(contract)},${q(owner)},'draft',now(),1);
    insert into private.invoice_series_approvals(id,claim_id,contract_id,contract_version,kind,currency,gross_amount,credit_amount,due_on,basis,note,approved_by,client_id)
    values (${q(approval)},${q(claim)},${q(contract)},1,'interim','EUR',100,0,current_date + 30,'{}','Fictional invoice reservation',${q(manager)},${q(randomUUID())});`,
  );
  assert.equal((await replace(manager, [selected])).status, "unavailable");
  assert.equal(
    await sql(
      `select gross_amount::text from private.invoice_series_approvals where id=${q(approval)} and revoked_at is null`,
    ),
    "100.00",
  );
  await sql(
    `update private.invoice_series_approvals set revoked_at=now(),revoked_by=${q(manager)},revocation_note='Fictional reservation withdrawal' where id=${q(approval)}`,
  );

  await sql(
    "insert into public.personal_events(user_id,title,starts_at,ends_at) select " +
      q(target) +
      ",'Fictional private booking',starts_at,ends_at from public.assignment_sessions where id=" +
      q(selected),
  );
  assert.equal((await replace(manager, [selected])).status, "conflict");
  assert.equal(
    await sql(
      "select (released_at is null)::text from public.assignment_sessions where id=" +
        q(selected),
    ),
    "true",
  );
  assert.equal(
    await sql("select count(*) from private.partial_teaching_replacements"),
    "0",
  );
  assert.equal(
    await sql(
      "select count(*) from public.notifications where user_id in (" +
        q(owner) +
        "," +
        q(target) +
        ") and kind in ('partial_teaching_replacement','claim_confirmed')",
    ),
    "0",
  );
  await sql("delete from public.personal_events where user_id=" + q(target));
  const key = randomUUID();
  const [result, replay] = await Promise.all([
    replace(manager, [selected], key),
    replace(manager, [selected], key),
  ]);
  assert.deepEqual(result, replay);
  assert.equal(result.status, "confirmed");
  await assert.rejects(
    replace(manager, [selected], key, "221.42"),
    sqlState("PT409"),
  );
  const kept = await sql(
    "select count(*) from public.assignment_sessions where claim_id=" +
      q(claim) +
      " and released_at is null",
  );
  assert.equal(kept, "2");
  assert.equal(
    await sql(
      "select total_amount::text from public.job_claims where id=" + q(claim),
    ),
    "600.00",
  );
  const cover = await sql(
    "select total_amount::text from public.job_claims where id=" +
      q(result.claim_id),
  );
  assert.equal(cover, "220.42");
  assert.equal(
    await sql(`select j.course_run_id::text || '/' || s.course_session_id::text
      from public.job_sessions s join public.jobs j on j.id=s.job_id where j.id=${q(result.job_id)}`),
    `${course}/${selectedCourseSlot}`,
  );
  assert.equal(
    await sql(
      "select count(*) from public.assignment_sessions s join public.assignment_sessions o on s.starts_at=o.starts_at and s.ends_at=o.ends_at where s.claim_id=" +
        q(result.claim_id) +
        " and o.id=" +
        q(selected) +
        " and s.released_at is null",
    ),
    "1",
  );
  assert.equal(
    await sql(
      "select count(*) from public.notifications where user_id in (" +
        q(owner) +
        "," +
        q(target) +
        ") and kind in ('partial_teaching_replacement','claim_confirmed')",
    ),
    "2",
  );
  // The signed cover fills the original teaching position without raising the course demand.
  const report = await actor(
    manager,
    "select public.training_control_center(current_date+9,current_date+14)",
    "aal2",
  ).then(json);
  assert.equal(report.operations.assigned_minutes, 360, JSON.stringify(report));
  assert.equal(report.operations.unassigned_minutes, 0);
  assert.equal(report.operations.partly_staffed, 0);
  const lifecycle = await actor(
    manager,
    "select public.job_lifecycle(" + q(job) + ")",
  ).then(json);
  assert.ok(lifecycle.partial_replaceable_claim_ids.includes(claim));
  const legacy = randomUUID();
  await sql(`insert into public.jobs(
      id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms,capacity,capacity_basis
    ) values (${q(legacy)},'Fictional former order','Fictional customer','online','published',100,'EUR','fixed_total',100,
      'Fictional historical agreement',3,'per_position');
    insert into public.job_claims(job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version)
    values (${q(legacy)},${q(owner)},${q(randomUUID())},100,'EUR','fixed_total',100,'Fictional historical agreement',1),
      (${q(legacy)},${q(target)},${q(randomUUID())},100,'EUR','fixed_total',100,'Fictional historical agreement',1);
    insert into public.job_sessions(job_id,starts_at,ends_at)
    values (${q(legacy)},clock_timestamp()+interval '20 days',clock_timestamp()+interval '20 days 3 hours');
    insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)
    select claim.id,claim.lecturer_id,slot.starts_at,slot.ends_at
    from public.job_claims claim join public.job_sessions slot on slot.job_id=claim.job_id
    where claim.job_id=${q(legacy)};`);
  const oldRows = await sql(`select jsonb_agg(to_jsonb(claim) order by claim.id)
    from public.job_claims claim where job_id=${q(legacy)}`);
  await sql(await readFile(new URL(
    "../supabase/migrations/20261207101200_single_lecturer_assignment.sql",
    import.meta.url,
  ), "utf8"));
  assert.equal(await sql(`select jsonb_agg(to_jsonb(claim) order by claim.id)
    from public.job_claims claim where job_id=${q(legacy)}`), oldRows);
  const migrated = await actor(manager, `select public.job_lifecycle(${q(legacy)})`).then(json);
  assert.equal(migrated.capacity, 2);
  assert.equal(migrated.confirmed_count, 2);
  assert.equal(migrated.open_positions, 0);
  assert.equal(migrated.can_set_capacity, false);
  await assert.rejects(sql(`insert into public.job_claims(
      job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version
    ) values (${q(legacy)},${q(unrelated)},${q(randomUUID())},100,'EUR','fixed_total',100,'Fictional historical agreement',1)`),
    sqlState("23514"));
  const released = await sql(`select id from public.job_claims where job_id=${q(legacy)} and lecturer_id=${q(owner)}`);
  assert.equal(await actor(manager, `select public.cancel_job_assignment(${q(released)},
    'Fictional historical booking cancelled',${q(randomUUID())})`), released);
  const afterRelease = await actor(manager, `select public.job_lifecycle(${q(legacy)})`).then(json);
  assert.equal(afterRelease.capacity, 1);
  assert.equal(afterRelease.confirmed_count, 1);
  assert.equal(afterRelease.open_positions, 0);
  assert.equal(await sql(`select status from public.jobs where id=${q(legacy)}`), "published");
  assert.equal(await sql(`select count(*) from private.partial_teaching_replacements where source_claim_id=${q(claim)}`), "1");
  assert.equal(await sql(`select total_amount::text from public.job_claims where id=${q(result.claim_id)}`), cover);
  assert.equal(await sql(`select count(*) from public.assignment_sessions where claim_id=${q(claim)} and released_at is null`), kept);
  await assert.rejects(replace(manager, [remaining]), sqlState("42883"));
  console.log("PASS historical cover and multi-lecturer bookings survive single-lecturer migration with receipts and fees intact");
}, { migrationsThrough: "20261207084557" });
