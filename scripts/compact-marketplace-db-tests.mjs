/** Compare the native card page and original offer response on one fictional dataset. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";
import {
  takeoverCompanyFixture,
  takeoverLecturerFixtures,
} from "./testing/takeover-fixtures.mjs";

await withTestDatabase("compact_marketplace", async ({ sql, actor }) => {
  const [
    admin,
    manager,
    lecturer,
    peer,
    customer,
    learner,
    company,
    otherCompany,
    template,
    run,
    topic,
  ] = Array.from({ length: 11 }, randomUUID);
  const roles = [
    [admin, "admin"],
    [manager, "management"],
    [lecturer, "lecturer"],
    [peer, "lecturer"],
    [customer, "client"],
    [learner, "participant"],
  ];
  const first = "d7111111-0000-4000-8000-000000000001";
  const numberOfSessions = 24;
  const title = "Fictional compact marketplace training";
  const customerName = "Fictional private marketplace customer";
  const campus = "Fictional private marketplace campus";
  const terms = "Fictional service terms for scheduled teaching. ".repeat(34);
  const excerpt =
    "Fictional exercise description for each teaching day. ".repeat(25);
  await sql(`insert into auth.users(id,email)
    values ${roles.map(([id]) => `(${q(id)},${q(`${id}@example.invalid`)})`).join(",")};
    insert into public.user_roles(user_id,role)
    values ${roles.map(([id, role]) => `(${q(id)},${q(role)})`).join(",")};
    insert into public.organisations(id,name) values (${q(company)},${q(customerName)}),
      (${q(otherCompany)},'Fictional unrelated customer');
    insert into public.client_organisation_memberships(user_id,organisation_id)
      values (${q(customer)},${q(otherCompany)});
    insert into public.course_templates(id,title,owner_organisation_id) values (${q(template)},${q(title)},${q(company)});
    insert into public.course_runs(id,template_id,organisation_id,published) values (${q(run)},${q(template)},${q(company)},true);
    insert into public.topics(id,label_de,label_en,kind,aliases)
      values (${q(topic)},'Fiktives Kurswerkzeug','Fictional course tool','tool',array['literal%_topic']);
    insert into public.lecturer_topics(user_id,topic_id,verified) values (${q(lecturer)},${q(topic)},true);
    insert into public.jobs(id,course_run_id,title,description,customer_name,location,delivery_type,status,
      amount,total_amount,currency,rate_unit,terms,requires_contract,created_at,created_by)
    select ('d7111111-0000-4000-8000-' || lpad(n::text,12,'0'))::uuid,
      case when n=1 then ${q(run)}::uuid end, ${q(title)} || ' ' || lpad(n::text,2,'0'),
      ${q(excerpt)} || ' searchable-tail-marker', ${q(customerName)},${q(campus)},'onsite','published',250,250,
      'EUR','fixed_total',${q(terms)},false,'2040-01-01T10:00:00Z',${q(admin)}
    from generate_series(1,51) n;
    insert into public.job_sessions(job_id,starts_at,ends_at)
    select job.id,'2060-01-01T23:30:00Z'::timestamptz + n * interval '1 day',
      '2060-01-02T01:30:00Z'::timestamptz + n * interval '1 day'
    from public.jobs job cross join generate_series(0,${numberOfSessions - 1}) n
    where job.id::text like 'd7111111-%';
    insert into public.job_requirements(job_id,topic_id) values (${q(first)},${q(topic)});
  `);
  await takeoverLecturerFixtures(sql, [lecturer]);
  await takeoverCompanyFixture(sql, admin, company);

  const json = (value) => `${q(JSON.stringify(value))}::jsonb`;
  const read = async (who, expression) =>
    JSON.parse(await actor(who, `select ${expression}`));
  const full = (filters = {}, cursor = null, limit = 50) =>
    `public.job_discovery(${json(filters)},${cursor ? json(cursor) : "null"},${limit})`;
  const cards = (filters = {}, cursor = null, limit = 50) =>
    `public.job_discovery('card',${json(filters)},${cursor ? json(cursor) : "null"},${limit})`;
  const exact = (id) => `public.job_detail(${q(id)})`;

  const policyVersion = await sql(
    "select coalesce(max(version),0) from private.compensation_policy",
  );
  await read(
    admin,
    `public.configure_compensation_policy(50,60,${policyVersion})`,
  );
  await actor(
    admin,
    `select public.set_job_commission(${q(first)},400,400,null)`,
  );

  // Both projections are read in one transaction at the same effective time.
  const filters = { q: title, sort: "soonest" };
  const report = await read(
    lecturer,
    `(
    with pages as materialized (select ${full(filters)} as legacy, ${cards(filters)} as compact)
    select jsonb_build_object('legacy',legacy,'compact',compact,
      'legacy_bytes',octet_length(legacy::text),'compact_bytes',octet_length(compact::text)) from pages
  )`,
  );
  const {
    legacy,
    compact,
    legacy_bytes: legacyBytes,
    compact_bytes: compactBytes,
  } = report;
  assert.equal(compact.items.length, 50);
  assert.deepEqual(
    compact.items.map(({ id }) => id),
    legacy.items.map(({ id }) => id),
  );
  assert.deepEqual(compact.next_cursor, legacy.next_cursor);
  assert.deepEqual(compact.filters, legacy.filters);
  assert.equal(compact.has_more, true);
  assert.equal(compact.as_of, legacy.as_of);
  assert.ok(compactBytes < legacyBytes / 4);
  console.log(
    `PASS Native 50-card JSON: ${legacyBytes} -> ${compactBytes} bytes (${(100 * (1 - compactBytes / legacyBytes)).toFixed(1)}% smaller)`,
  );

  const card = compact.items[0];
  assert.equal(card.id, first);
  assert.deepEqual(Object.keys(card).sort(), [
    "company_internal",
    "currency",
    "customer_hidden",
    "customer_name",
    "delivery_summary",
    "delivery_type",
    "description",
    "first_starts_at",
    "id",
    "location",
    "session_count",
    "status",
    "time_zone",
    "title",
    "total_amount",
    "urgent_reopened_at",
  ]);
  assert.equal(card.description, `${excerpt.slice(0, 480)}…`);
  assert.equal(card.session_count, numberOfSessions);
  assert.equal(card.first_starts_at, legacy.items[0].job_sessions[0].starts_at);
  assert.equal(card.total_amount, 200);
  assert.equal(card.customer_hidden, true);
  assert.equal(card.customer_name, "");
  assert.equal(card.location, "");
  const staffPage = await read(manager, cards({ q: title }));
  assert.equal(staffPage.items[0].total_amount, null);
  assert.equal(staffPage.items[0].customer_name, customerName);
  assert.equal(staffPage.items[0].location, campus);
  for (const who of [customer, learner])
    await assert.rejects(() => read(who, cards()), /42501/);
  await assert.rejects(() => read(customer, exact(first)), /42501/);
  await assert.rejects(
    () => read(lecturer, "public.job_discovery('unknown')"),
    /22023/,
  );
  const second = await read(lecturer, cards(filters, legacy.next_cursor));
  assert.equal(second.items.length, 1);
  assert.equal(second.has_more, false);
  await assert.rejects(
    () => read(peer, cards(filters, compact.next_cursor)),
    /22023/,
  );
  await assert.rejects(
    () => read(lecturer, cards({ q: "changed filter" }, compact.next_cursor)),
    /22023/,
  );
  const dateQuery = {
    topic_ids: [topic],
    q: "searchable-tail-marker",
    from: "2060-01-02",
    to: "2060-01-02",
    zone: "Europe/Berlin",
  };
  assert.deepEqual(
    (await read(lecturer, cards(dateQuery))).items.map(({ id }) => id),
    [first],
  );
  assert.deepEqual(
    (
      await read(
        lecturer,
        cards({ ...dateQuery, from: "2060-01-01", to: "2060-01-01" }),
      )
    ).items,
    [],
  );
  assert.deepEqual(
    (await read(lecturer, cards({ q: customerName }))).items,
    [],
  );
  console.log(
    "PASS Exact cursor, date, searchable full text, customer visibility and restricted quote match the legacy path",
  );

  const offer = await read(lecturer, exact(first));
  assert.deepEqual(offer, legacy.items[0]);
  assert.equal(offer.terms, terms);
  assert.equal(offer.description, `${excerpt} searchable-tail-marker`);
  const accepted = await read(
    lecturer,
    `public.claim_job(${q(first)},${q(randomUUID())},${offer.terms_version})`,
  );
  assert.equal(accepted.status, "confirmed");
  assert.equal(
    await sql(
      `select count(*) from public.assignment_sessions where claim_id=${q(accepted.claim_id)}`,
    ),
    String(numberOfSessions),
  );
  assert.equal(
    await sql(
      `select total_amount::text from public.job_claims where id=${q(accepted.claim_id)}`,
    ),
    "200.00",
  );
  assert.equal(
    await sql(`select has_function_privilege('authenticated','private.job_discovery_projected_item(uuid,boolean)','EXECUTE')
    or has_function_privilege('anon','public.job_discovery(text,jsonb,jsonb,integer)','EXECUTE')
    or has_function_privilege('service_role','public.job_discovery(text,jsonb,jsonb,integer)','EXECUTE')`),
    "f",
  );
  console.log(
    "PASS Exact detail keeps the complete terms and atomic claim accepts all scheduled sessions at the authorized fee",
  );
});
