/** Verify lossless configured offer compensation across distinct native job sessions. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { readFile } from "node:fs/promises";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("course_json_compensation", async ({ sql, actor }) => {
  const [admin, manager, company] = Array.from({ length: 3 }, randomUUID);
  await sql(`
    insert into auth.users(id,email,email_confirmed_at) values
      (${q(admin)},'finance@example.invalid',now()),(${q(manager)},'management@example.invalid',now());
    insert into public.user_roles(user_id,role) values
      (${q(admin)},'admin'),(${q(manager)},'management');
    insert into public.organisations(id,name) values(${q(company)},'Fictional provider');
    insert into private.compensation_policy(singleton,version,regular_percent,senior_percent,updated_by)
      values(true,1,55,65,${q(admin)}) on conflict (singleton) do nothing;
  `);
  const first = {
    starts_at: "2064-04-04T10:00:00+02:00",
    ends_at: "2064-04-04T11:00:00+02:00",
  };
  const second = {
    starts_at: "2064-04-05T10:00:00+02:00",
    ends_at: "2064-04-05T11:00:00+02:00",
  };
  const training = {
    configuration: {
      unit_minutes: 45,
      components: [
        {
          kind: "on_site",
          label: "Fictional site allowance",
          basis: "physical_session",
          treatment: "pass_through",
          customer_rate: "12.00",
          reason: "A different rate for the second day.",
          session_rates: [{ ...second, rate: "31.25" }],
        },
        {
          kind: "preparation",
          label: "Fictional preparation",
          basis: "teaching_hour",
          treatment: "custom",
          customer_rate: "10.00",
          agreed_rate: "4.00",
          reason: "Fictional agreed split.",
        },
      ],
    },
    unpaid_breaks: [{ ...first, minutes: 15 }],
    physical_sessions: [first, second],
  };
  const packageFor = (patch = {}) => ({
    format: "luminovia.course",
    version: 1,
    course: { title: "Fictional portable compensation" },
    run: {
      delivery_type: "onsite",
      time_zone: "Europe/Berlin",
      venue: "Fictional training centre",
      sessions: [first, second],
    },
    offer: {
      linked_course: false,
      audience: "marketplace",
      terms: "Fictional portable offer terms.",
      pricing: {
        basis: "gross",
        amount: 100,
        total_amount: 200,
        currency: "EUR",
        rate_unit: "per_hour",
        platform_percent: 36.5,
      },
      requires_contract: false,
      training_components: training,
      ...patch,
    },
  });
  const rpc = (who, query) =>
    actor(who, `select to_jsonb(public.${query})`, "aal2").then(JSON.parse);
  const load = (
    pack,
    { who = admin, publish = false, request = randomUUID() } = {},
  ) =>
    rpc(
      who,
      `import_course_json(${q(request)},${q(company)},${q(JSON.stringify(pack))}::jsonb,${publish})`,
    );
  const dump = (job, who = admin) =>
    rpc(who, `course_json_export(null,null,${q(job)},false,false,false)`);
  const nativePlan = (job) =>
    rpc(admin, `training_offer_compensation(${q(job)},'read')`);
  const canonical = (value) => {
    const portable = structuredClone(value);
    const intervals = [portable.unpaid_breaks, portable.physical_sessions];
    for (const component of portable.configuration.components) {
      if (component.session_rates) intervals.push(component.session_rates);
    }
    for (const group of intervals) {
      for (const entry of group) {
        entry.starts_at = new Date(entry.starts_at).toISOString();
        entry.ends_at = new Date(entry.ends_at).toISOString();
      }
    }
    return portable;
  };

  // Keep the downloadable commercial example executable as its illustrative
  // dates age. All linked session overrides are moved to the same test year.
  const shipped = JSON.parse(
    (
      await readFile(
        new URL(
          "./examples/course-json/luminovia-auftrag-verguetung-beispiel.json",
          import.meta.url,
        ),
        "utf8",
      )
    ).replaceAll("2027-", "2064-"),
  );
  const shippedResult = await load(shipped, { publish: true });
  assert.equal(shippedResult.published, true);
  const shippedExport = await dump(shippedResult.job_id);
  assert.equal(shippedExport.offer.location, shipped.offer.location);
  assert.deepEqual(
    canonical(shippedExport.offer.training_components),
    canonical(shipped.offer.training_components),
  );

  const imported = await load(packageFor());
  const source = await nativePlan(imported.job_id);
  const [sourceFirst, sourceSecond] = source.sessions;
  assert.deepEqual(source.plan.unpaid_breaks, { [sourceFirst.id]: 15 });
  assert.deepEqual(source.plan.configuration.components[0].session_rates, {
    [sourceSecond.id]: "31.25",
  });
  assert.equal(source.preview.physical_days, 2);
  assert.equal(source.preview.paid_teaching_minutes, 105);
  assert.equal(
    await sql(`select status from public.jobs where id=${q(imported.job_id)}`),
    "draft",
  );
  assert.equal(
    await sql(
      `select count(*) from public.notifications where resource_id=${q(imported.job_id)}`,
    ),
    "0",
  );

  const portable = await dump(imported.job_id);
  assert.deepEqual(
    canonical(portable.offer.training_components),
    canonical(training),
  );
  assert.equal(JSON.stringify(portable).includes(sourceFirst.id), false);
  assert.equal(JSON.stringify(portable).includes(sourceSecond.id), false);
  assert.equal(portable.offer.training_components.accepted, undefined);
  assert.equal(portable.offer.training_components.preview, undefined);

  const request = randomUUID();
  const copy = await load(portable, { request });
  assert.deepEqual(await load(portable, { request }), copy);
  assert.notEqual(copy.job_id, imported.job_id);
  const target = await nativePlan(copy.job_id);
  const [targetFirst, targetSecond] = target.sessions;
  assert.notEqual(targetFirst.id, sourceFirst.id);
  assert.notEqual(targetSecond.id, sourceSecond.id);
  assert.deepEqual(target.plan.unpaid_breaks, { [targetFirst.id]: 15 });
  assert.deepEqual(target.plan.configuration.components[0].session_rates, {
    [targetSecond.id]: "31.25",
  });
  assert.equal(target.preview.customer_total, source.preview.customer_total);
  assert.equal(target.preview.lecturer_total, source.preview.lecturer_total);
  assert.deepEqual(
    (await dump(copy.job_id)).offer.training_components,
    portable.offer.training_components,
  );

  const published = await load(portable, { publish: true });
  assert.equal(
    await sql(`select status from public.jobs where id=${q(published.job_id)}`),
    "published",
  );
  assert.equal(
    (await nativePlan(published.job_id)).preview.customer_total,
    source.preview.customer_total,
  );

  // Course delivery is installed before offer compensation. A mixed course
  // keeps the on-site rate on its exact physical day after another transfer.
  const mixed = packageFor({
    linked_course: true,
    training_components: { ...training, physical_sessions: [second] },
  });
  mixed.run.delivery_type = "online";
  mixed.run.delivery = {
    defaults: { mode: "online" },
    overrides_enabled: true,
    overrides: [{ ...second, config: { mode: "onsite" } }],
  };
  const mixedSource = await load(mixed);
  const mixedFile = await dump(mixedSource.job_id);
  assert.deepEqual(
    canonical(mixedFile.offer.training_components).physical_sessions,
    canonical(mixed.offer.training_components).physical_sessions,
  );
  const mixedTarget = await load(mixedFile);
  const mixedNative = await nativePlan(mixedTarget.job_id);
  assert.deepEqual(
    mixedNative.sessions.map(({ physical }) => physical),
    [false, true],
  );
  assert.deepEqual(mixedNative.plan.configuration.components[0].session_rates, {
    [mixedNative.sessions[1].id]: "31.25",
  });
  assert.equal(mixedNative.preview.physical_days, 1);

  // The narrow delegated percentage authority still works for plain offers,
  // but it must never disclose separately configured finance components.
  const operationalDraft = await load(
    packageFor({ training_components: undefined }),
    { who: manager },
  );
  const operationalBefore = await dump(operationalDraft.job_id, manager);
  assert.equal(operationalBefore.offer.training_components, undefined);
  const operationalSlots = await nativePlan(operationalDraft.job_id);
  await rpc(
    admin,
    `training_offer_compensation(${q(operationalDraft.job_id)},'save',${operationalSlots.terms_version},
    ${q(
      JSON.stringify({
        configuration: {
          unit_minutes: 45,
          components: [training.configuration.components[1]],
        },
        unpaid_breaks: {},
      }),
    )}::jsonb)`,
  );
  await assert.rejects(dump(operationalDraft.job_id, manager), /42501/);
  const preservedCount = await sql("select count(*) from public.jobs");
  await assert.rejects(load(portable, { who: manager }), /42501/);

  const unmatched = packageFor({
    training_components: {
      ...training,
      unpaid_breaks: [
        { ...first, ends_at: "2064-04-04T10:59:00+02:00", minutes: 15 },
      ],
    },
  });
  await assert.rejects(
    load(unmatched),
    /course_json_training_session_unmatched/,
  );
  await assert.rejects(
    load(
      packageFor({
        training_components: {
          ...training,
          unpaid_breaks: [training.unpaid_breaks[0], training.unpaid_breaks[0]],
        },
      }),
    ),
    /course_json_training_session_unmatched/,
  );

  const online = packageFor();
  online.run.delivery_type = "online";
  await assert.rejects(load(online), /course_json_training_delivery_mismatch/);
  await assert.rejects(
    load(
      packageFor({
        pricing: {
          ...packageFor().offer.pricing,
          basis: "net",
          platform_percent: undefined,
        },
      }),
    ),
    /course_json_training_gross_required/,
  );
  assert.equal(await sql("select count(*) from public.jobs"), preservedCount);

  await rpc(
    admin,
    `manage_job_offer(${q(copy.job_id)},'edit',${await sql(
      `select lifecycle_version from public.jobs where id=${q(copy.job_id)}`,
    )},${q(randomUUID())},${q(
      JSON.stringify({
        sessions: [first, { ...second, ends_at: "2064-04-05T11:15:00+02:00" }],
      }),
    )}::jsonb)`,
  );
  await assert.rejects(
    dump(copy.job_id),
    /course_json_training_session_unmatched/,
  );
  console.log(
    "Portable compensation retained exact slot configuration, finance gates and publishing order.",
  );
});
