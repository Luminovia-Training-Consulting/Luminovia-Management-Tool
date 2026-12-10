/** Verify optional portable unit-rate totals through the staff and company RPCs. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("course_json_rate_totals", async ({ actor, sql }) => {
  const [admin, manager, customer, provider, otherProvider] = Array.from(
    { length: 5 },
    randomUUID,
  );
  await sql(`
    insert into auth.users(id,email_confirmed_at) values (${q(admin)},now()),(${q(manager)},now()),(${q(customer)},now());
    insert into public.user_roles(user_id,role) values (${q(admin)},'admin'),(${q(manager)},'management'),(${q(customer)},'client');
    insert into public.organisations(id,name) values (${q(provider)},'Fictional provider'),(${q(otherProvider)},'Fictional other provider');
    insert into public.client_organisation_memberships(user_id,organisation_id) values (${q(customer)},${q(provider)});
  `);

  const first = {
    starts_at: "2064-05-04T10:00:00+02:00",
    ends_at: "2064-05-04T11:30:00+02:00",
  };
  const second = {
    starts_at: "2064-05-05T10:00:00+02:00",
    ends_at: "2064-05-05T10:30:00+02:00",
  };
  const pack = (unit, amount, options = {}) => ({
    format: "luminovia.course",
    version: 1,
    course: {
      title: options.title ?? "Fictional quantity-tested course",
      description: "Fictional learning objectives and exercises.",
    },
    run: {
      time_zone: "Europe/Berlin",
      delivery_type: "online",
      sessions: options.sessions ?? [first],
    },
    offer: {
      linked_course: options.linked ?? false,
      audience: "marketplace",
      terms: "Fictional assignment terms.",
      pricing: {
        basis: options.basis ?? "gross",
        amount,
        rate_unit: unit,
        currency: "EUR",
        ...options.pricing,
      },
      ...options.offer,
    },
  });
  const rpc = (who, name, args) =>
    actor(
      who,
      `
      set local request.path = ${q(`/rpc/${name}`)};
      set local request.method = 'POST';
      select public.require_portal_access();
      select to_jsonb(public.${name}(${args}));`,
      "aal2",
    ).then(JSON.parse);
  const load = (
    payload,
    {
      who = admin,
      org = provider,
      request = randomUUID(),
      batch = false,
      publish = false,
    } = {},
  ) => {
    const company = who === customer;
    const name = `${company ? "company_" : ""}import_course_json${batch ? "_batch_item" : ""}`;
    const trailing = `${company ? "" : `,${publish}`}${batch ? ",false" : ""}`;
    return rpc(
      who,
      name,
      `${q(request)},${q(org)},${q(JSON.stringify(payload))}::jsonb${trailing}`,
    );
  };
  const exportedPrice = async (id, who = admin) =>
    (
      await rpc(
        who,
        "course_json_export",
        `null,null,${q(id)},false,false,false`,
      )
    ).offer.pricing;
  const customerPrice = (id) =>
    sql(
      `select payload->>'gross_total_amount' from private.client_course_requests where id=${q(id)}`,
    ).then(Number);

  const overnight = {
    starts_at: "2064-05-04T21:00:00Z",
    ends_at: "2064-05-04T22:00:00.000001Z",
  };
  const dailyPackage = pack("per_day", 125.01, {
    basis: "net",
    title: "Fictional midnight block",
    sessions: [first, overnight],
  });
  const dailyKey = randomUUID();
  const daily = await load(dailyPackage, {
    who: manager,
    request: dailyKey,
    publish: true,
  });
  assert.equal(daily.published, true);
  assert.equal(
    (await exportedPrice(daily.job_id, manager)).total_amount,
    250.02,
  );
  assert.deepEqual(
    await load(dailyPackage, {
      who: manager,
      request: dailyKey,
      publish: true,
    }),
    daily,
  );
  const explicitEquivalent = structuredClone(dailyPackage);
  explicitEquivalent.offer.pricing.total_amount = 250.02;
  await assert.rejects(
    load(explicitEquivalent, {
      who: manager,
      request: dailyKey,
      publish: true,
    }),
    /PT409/,
  );
  const explicitLegacy = await load(
    pack("per_day", 125.01, {
      basis: "net",
      pricing: { total_amount: 199.99 },
    }),
  );
  assert.equal(
    (await exportedPrice(explicitLegacy.job_id)).total_amount,
    199.99,
  );

  const training = {
    configuration: {
      unit_minutes: 30,
      components: [
        {
          kind: "preparation",
          label: "Fictional allowance",
          basis: "teaching_hour",
          treatment: "custom",
          customer_rate: "10.00",
          agreed_rate: "4.00",
          reason: "Fictional rate.",
        },
      ],
    },
    unpaid_breaks: [
      {
        starts_at: "2064-05-04T08:00:00Z",
        ends_at: "2064-05-04T09:30:00Z",
        minutes: 15,
      },
    ],
    physical_sessions: [],
  };
  const trainingPackage = pack("per_teaching_unit", 20.01, {
    linked: true,
    title: "Fictional thirty-minute units",
    sessions: [first, second],
    offer: { training_components: training },
  });
  const linked = await load(trainingPackage, { batch: true });
  assert.ok(linked.course_run_id);
  assert.equal((await exportedPrice(linked.job_id)).total_amount, 70.04);
  await assert.rejects(load(trainingPackage, { who: manager }), /42501/);
  const badBreak = structuredClone(trainingPackage);
  badBreak.offer.training_components.unpaid_breaks[0].minutes = 91;
  await assert.rejects(
    load(badBreak),
    /22023.*course_json_price_quantity_invalid/,
  );

  const { offer: planOffer, ...courseOnly } = pack("per_hour", 49.99, {
    linked: true,
    title: "Fictional saved course available through planning",
  });
  const savedCourse = await load(courseOnly);
  const savedRun = await rpc(
    admin,
    "course_catalogue_json_read",
    `'course_run',${q(savedCourse.course_run_id)}`,
  );
  const plan = {
    format: "luminovia.platform.plan",
    version: 1,
    operations: [
      {
        key: "derived-offer",
        kind: "job",
        action: "create",
        values: {
          organisation_id: provider,
          run_id: savedRun.id,
          run_revision: savedRun.revision,
          offer: planOffer,
        },
      },
    ],
  };
  const planned = await rpc(
    admin,
    "platform_json_plan",
    `${q(JSON.stringify(plan))}::jsonb,${q(randomUUID())},true`,
  );
  assert.equal(
    (await exportedPrice(planned.results[0].id)).total_amount,
    74.99,
  );

  const hourlyPackage = pack("per_hour", 49.99, {
    title: "Fictional hourly request",
  });
  const companyKey = randomUUID();
  const customerDraft = await load(hourlyPackage, {
    who: customer,
    request: companyKey,
    batch: true,
  });
  assert.equal(customerDraft.job_id, null);
  assert.equal(customerDraft.published, false);
  assert.equal(await customerPrice(customerDraft.client_request_id), 74.99);
  assert.deepEqual(
    await load(hourlyPackage, {
      who: customer,
      request: companyKey,
      batch: true,
    }),
    customerDraft,
  );
  await assert.rejects(
    load(hourlyPackage, { who: customer, org: otherProvider }),
    /42501/,
  );
  const customerUnits = await load(pack("per_teaching_unit", 19.99), {
    who: customer,
  });
  assert.equal(await customerPrice(customerUnits.client_request_id), 39.98);
  const customerOverride = await load(
    pack("per_hour", 49.99, { pricing: { total_amount: 99.02 } }),
    { who: customer },
  );
  assert.equal(await customerPrice(customerOverride.client_request_id), 99.02);

  for (const who of [admin, customer]) {
    await assert.rejects(load(pack("fixed_total", 200), { who }), /22023/);
    await assert.rejects(
      load(pack("per_hour", 49.99, { pricing: { total_amount: null } }), {
        who,
      }),
      /22023/,
    );
    await assert.rejects(
      load(pack("per_hour", 9999999999.99), { who }),
      /22023.*course_json_price_total_invalid/,
    );
    const excessPrecision = {
      ...first,
      ends_at: "2064-05-04T11:30:00.0000001+02:00",
    };
    await assert.rejects(
      load(pack("per_hour", 49.99, { sessions: [excessPrecision] }), { who }),
      /22023.*course_json_price_quantity_invalid/,
    );
  }
  assert.equal(
    await sql(
      "select has_function_privilege('authenticated','private.course_json_rate_total(text,numeric,text,jsonb,jsonb,jsonb)','EXECUTE')",
    ),
    "f",
  );
  console.log(
    "PASS Staff, linked and batch/company rate-only JSON totals preserve exact cents, roles, explicit totals and request identity",
  );
});
