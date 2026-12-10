/** Check company course-to-assignment navigation and redaction on native PostgreSQL. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { z } from "zod";
import { portalOpenApi } from "../src/features/developer-api/contract.ts";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("company_course_assignments", async ({ sql, actor }) => {
  const [admin, client, outsider, lecturer, company, foreignCompany, template] =
    Array.from({ length: 7 }, randomUUID);
  const accounts = [
    [admin, "admin"],
    [client, "client"],
    [outsider, "client"],
    [lecturer, "lecturer"],
  ];
  const entries = [
    {
      key: "own",
      title: "Fictional assigned course",
      status: "filled",
      claim: true,
    },
    {
      key: "foreign",
      title: "Fictional other company",
      status: "filled",
      owner: foreignCompany,
    },
    { key: "draft", title: "Fictional unassigned offer", status: "draft" },
    {
      key: "archivedJob",
      title: "Fictional archived offer",
      status: "archived",
      claim: true,
    },
    {
      key: "archivedCourse",
      title: "Fictional archived course",
      status: "filled",
      claim: true,
      archived: true,
    },
    {
      key: "started",
      title: "Fictional started course",
      status: "filled",
      claim: true,
      started: true,
    },
    {
      key: "ambiguous",
      title: "Fictional ambiguous ownership",
      status: "draft",
    },
    {
      key: "ledger",
      title: "Fictional mismatched booked company",
      status: "filled",
      claim: true,
    },
  ];
  const courses = Object.fromEntries(
    entries.map((entry) => [
      entry.key,
      {
        ...entry,
        owner: entry.owner ?? company,
        run: randomUUID(),
        job: randomUUID(),
        claim: entry.claim ? randomUUID() : null,
      },
    ]),
  );
  const all = Object.values(courses);
  await sql(`
    insert into auth.users(id,email,email_confirmed_at)
      values ${accounts.map(([id, role], index) => `(${q(id)},${q(`fictional-course-${role}-${index}@example.invalid`)},now())`).join(",")};
    insert into public.user_roles(user_id,role)
      values ${accounts.map(([id, role]) => `(${q(id)},${q(role)})`).join(",")};
    insert into public.organisations(id,name)
      values (${q(company)},'Fictional company'),(${q(foreignCompany)},'Fictional other company');
    insert into public.client_organisation_memberships(user_id,organisation_id)
      values (${q(client)},${q(company)}),(${q(outsider)},${q(foreignCompany)});
    insert into public.course_templates(id,title) values (${q(template)},'Fictional course template');
    insert into public.course_runs(id,template_id,organisation_id,archived_at)
      values ${all.map(({ run, owner, archived }) => `(${q(run)},${q(template)},${q(owner)},${archived ? "now()" : "null"})`).join(",")};
    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,
      amount,total_amount,currency,rate_unit,terms,created_by)
      values ${all.map(({ job, run, title, status }) => `(${q(job)},${q(run)},${q(title)},'Fictional company','online',${q(status)},100,100,'EUR','fixed_total','Private accepted terms',${q(admin)})`).join(",")};
    insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,
      amount,total_amount,currency,rate_unit,terms,terms_version)
      values ${all
        .filter(({ claim }) => claim)
        .map(
          ({ claim, job }) =>
            `(${q(claim)},${q(job)},${q(lecturer)},${q(randomUUID())},'confirmed',100,100,'EUR','fixed_total','Private accepted terms',1)`,
        )
        .join(",")};
    insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)
      values ${all
        .filter(({ claim }) => claim)
        .map(({ claim, started }, index) => {
          const offset = (started ? -20 : 20) + index;
          return `(${q(claim)},${q(lecturer)},now()+interval '${offset} days',now()+interval '${offset} days 1 hour')`;
        })
        .join(",")};
    insert into private.job_commission_offers(job_id,organisation_id,gross_amount,gross_total_amount,
      platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency)
      values (${q(courses.ambiguous.job)},${q(foreignCompany)},200,200,50,100,100,100,'EUR');
    insert into private.claim_revenue_ledger(claim_id,job_id,organisation_id,lecturer_id,
      gross_amount,gross_total_amount,platform_percent,platform_total_amount,
      lecturer_net_amount,lecturer_net_total_amount,currency)
      values (${q(courses.ledger.claim)},${q(courses.ledger.job)},${q(foreignCompany)},${q(lecturer)},
        200,200,50,100,100,100,'EUR');
  `);

  async function read(who, name, target, method = "GET") {
    return JSON.parse(
      await actor(
        who,
        `
        set local request.path='/rpc/${name}';
        set local request.method=${q(method)};
        select public.require_portal_access();
        select public.${name}(${q(target)});
      `,
      ),
    );
  }
  const response = z.fromJSONSchema(
    portalOpenApi("https://portal.example.invalid").paths[
      "/rest/v1/rpc/company_course_assignments"
    ].get.responses["200"].content["application/json"].schema,
  );
  const assignments = async (key, who = client) =>
    response.parse(
      await read(who, "company_course_assignments", courses[key].run),
    );
  const projected = (key, actionable = false) => [
    {
      id: courses[key].job,
      title: courses[key].title,
      can_request_change: actionable,
    },
  ];

  assert.deepEqual(await assignments("own"), projected("own", true));
  assert.deepEqual(
    await read(client, "company_course_assignments", courses.own.run, "POST"),
    projected("own", true),
  );
  assert.deepEqual(await assignments("draft"), projected("draft"));
  assert.deepEqual(await assignments("archivedJob"), projected("archivedJob"));
  assert.deepEqual(
    await assignments("archivedCourse"),
    projected("archivedCourse"),
  );
  assert.deepEqual(await assignments("started"), projected("started"));
  assert.deepEqual(await assignments("ledger"), projected("ledger"));
  assert.deepEqual(await assignments("ambiguous"), []);
  await assert.rejects(() => assignments("foreign"), /42501/);
  await assert.rejects(() => assignments("own", outsider), /42501/);
  await assert.rejects(() => assignments("own", admin), /42501/);
  assert.deepEqual(
    await assignments("foreign", outsider),
    projected("foreign"),
  );

  const detail = await read(client, "job_detail", courses.own.job);
  assert.equal(detail.id, courses.own.job);
  assert.equal(detail.dispatch_only, true);
  assert.equal(detail.amount, null);
  assert.equal(detail.total_amount, null);
  assert.equal(detail.terms, "");
  await assert.rejects(
    () => read(client, "job_detail", courses.ambiguous.job),
    /42501/,
  );
  assert.equal(
    await actor(
      client,
      `select count(*) from public.jobs where id=${q(courses.own.job)}`,
    ),
    "0",
  );

  await sql(
    `insert into private.company_premium_settings(organisation_id,enabled) values (${q(company)},true)`,
  );
  assert.deepEqual(await assignments("own"), projected("own", true));
  await actor(admin, "select public.set_platform_lms_enabled(false,0)", "aal2");
  assert.deepEqual(await assignments("own"), projected("own", true));
  assert.equal(
    (await read(client, "job_detail", courses.own.job)).id,
    courses.own.job,
  );
  await sql(`update public.client_organisation_memberships set removed_at=now()
    where user_id=${q(client)} and organisation_id=${q(company)}`);
  await assert.rejects(() => assignments("own"), /42501/);
  await assert.rejects(
    () =>
      sql(
        `set role anon; select public.company_course_assignments(${q(courses.own.run)})`,
      ),
    /42501/,
  );
  console.log(
    "PASS company assignment list, exact request eligibility, archive history, redaction, GET/POST and live tenant revocation",
  );
});
