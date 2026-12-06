/** Exercise company course contact precedence through the normal scoped RPCs. */
import { takeoverLecturerFixtures } from "./testing/takeover-fixtures.mjs";
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import {
  applyPasswordOnlyPermissionPolicy,
  quoteSql as q,
  withTestDatabase,
} from "./testing/database.mjs";

await withTestDatabase("company_contact", async ({ sql, actor }) => {
  await applyPasswordOnlyPermissionPolicy(sql);
  const [
    manager,
    lecturer,
    client,
    foreignClient,
    company,
    otherCompany,
    primary,
    latest,
    alternate,
    foreign,
    existingRun,
    template,
  ] = Array.from({ length: 12 }, randomUUID);
  await sql(`
    insert into auth.users(id,email) values
      (${q(manager)},'manager@example.invalid'),(${q(lecturer)},'lecturer@example.invalid'),
      (${q(client)},'client@example.invalid'),(${q(foreignClient)},'foreign@example.invalid');
    insert into public.user_roles(user_id,role) values
      (${q(manager)},'management'),(${q(lecturer)},'lecturer'),
      (${q(client)},'client'),(${q(foreignClient)},'client');
    insert into public.organisations(id,name) values
      (${q(company)},'Fictional company'),(${q(otherCompany)},'Other fictional company');
    insert into public.client_organisation_memberships(user_id,organisation_id) values
      (${q(client)},${q(company)}),(${q(foreignClient)},${q(otherCompany)});
    insert into public.organisation_contacts(id,organisation_id,name,email,phone,created_at,notes) values
      (${q(primary)},${q(company)},'Configured contact','default@example.invalid','','2020-01-01','Private company note'),
      (${q(alternate)},${q(company)},'Course contact','','+49 40 123','2020-01-02','Private course note'),
      (${q(latest)},${q(company)},'Newest contact','invalid','++123','2020-01-03',''),
      (${q(foreign)},${q(otherCompany)},'Other company contact','other@example.invalid','','2020-01-04','');
    insert into public.course_templates(id,title) values (${q(template)},'Existing fictional course');
    insert into public.course_runs(id,template_id,organisation_id,created_at)
      values (${q(existingRun)},${q(template)},${q(company)},'2020-01-01');
  `);
  await takeoverLecturerFixtures(sql, [lecturer]);
  const rpc = async (who, name, ...args) =>
    JSON.parse(
      await actor(
        who,
        `select to_jsonb(public.${name}(${args
          .map((arg) =>
            arg === null
              ? "null"
              : typeof arg === "number"
                ? String(arg)
                : typeof arg === "object"
                  ? q(JSON.stringify(arg)) + "::jsonb"
                  : q(arg),
          )
          .join(",")}))`,
      ),
    );

  const start = Date.now() + 5 * 86_400_000;
  const job = await rpc(
    manager,
    "create_capacity_job",
    {
      title: "Fictional assignment",
      customer_name: "Fictional company",
      delivery_type: "online",
      status: "published",
      currency: "EUR",
      rate_unit: "fixed_total",
      amount: 150,
      total_amount: 150,
      terms: "Agreed fictional terms",
      requires_contract: false,
      sessions: [
        {
          starts_at: new Date(start).toISOString(),
          ends_at: new Date(start + 7_200_000).toISOString(),
        },
      ],
    },
    1,
    randomUUID(),
    company,
  );
  const run = await sql(
    `select course_run_id from public.jobs where id = ${q(job)}`,
  );
  const directory = (who = manager) =>
    rpc(who, "company_class_directory", company);
  const workspace = (who = manager, course = run) =>
    rpc(who, "course_workspace", course);
  const managerBriefing = () => rpc(manager, "job_briefing", job);
  const lecturerBriefing = () => rpc(lecturer, "job_briefing", job);
  assert.equal((await managerBriefing()).fallback_contact, null);
  assert.equal((await directory()).contact_id, null);
  assert.equal((await directory()).contact_source, null);
  assert.equal((await workspace()).contact, null);
  assert.equal((await workspace()).contact_source, null);
  // Dispatch and transactional mail retain their established separate fallback.
  assert.equal(
    await sql(`select private.dispatch_contact(${q(company)})->>'name'`),
    "Newest contact",
  );
  await assert.rejects(
    rpc(manager, "save_company_dispatch_settings", company, foreign),
    /42501/,
  );
  await assert.rejects(directory(foreignClient), /42501/);
  await assert.rejects(workspace(foreignClient), /42501/);
  await assert.rejects(
    rpc(foreignClient, "save_company_dispatch_settings", company, primary),
    /42501/,
  );

  await sql(
    `update public.organisation_contacts set archived_at = now() where id = ${q(alternate)}`,
  );
  assert.equal((await directory()).contact_source, "company_single");
  assert.equal((await directory()).contact_id, primary);
  for (const course of [existingRun, run]) {
    const state = await workspace(manager, course);
    assert.equal(state.contact_source, "company_single");
    assert.equal(state.selected_contact_id ?? null, null);
    assert.deepEqual(state.contact, {
      name: "Configured contact",
      email: "default@example.invalid",
      phone: "",
    });
  }
  assert.equal(
    await sql(`select count(*) from private.course_workspace_settings
    where run_id in (${q(existingRun)}, ${q(run)}) and contact_id is not null`),
    "0",
  );
  assert.equal(
    (await managerBriefing()).fallback_contact.name,
    "Configured contact",
  );
  await sql(
    `update public.organisation_contacts set archived_at = null where id = ${q(alternate)}`,
  );

  const configured = await rpc(
    client,
    "save_company_dispatch_settings",
    company,
    primary,
  );
  assert.equal(configured.contact_id, primary);
  assert.equal(configured.contact_source, "company_default");
  assert.equal((await workspace(client)).contact_source, "company_default");
  assert.equal(
    (await managerBriefing()).fallback_contact.name,
    "Configured contact",
  );
  assert.equal((await lecturerBriefing()).fallback_contact, null);

  const claim = await rpc(lecturer, "claim_job", job, randomUUID(), 1);
  assert.equal(claim.status, "confirmed");
  assert.equal(
    (await lecturerBriefing()).fallback_contact.name,
    "Configured contact",
  );
  assert.equal((await workspace(lecturer)).contact_source, "company_default");

  await sql(
    `insert into private.company_premium_settings(organisation_id,enabled) values (${q(company)},true)`,
  );
  assert.equal((await workspace()).contact_source, "company_default");
  const selectCourseContact = async (contactId) =>
    rpc(
      manager,
      "course_workspace_action",
      run,
      "contact_select",
      { contact_id: contactId },
      (await workspace()).settings_version,
    );
  await assert.rejects(selectCourseContact(foreign), /42501/);
  await selectCourseContact(alternate);
  assert.equal((await workspace()).contact_source, "course");
  assert.equal((await workspace()).selected_contact_id, alternate);
  assert.equal(
    (await lecturerBriefing()).fallback_contact.name,
    "Course contact",
  );
  assert.equal(
    (await workspace(manager, existingRun)).contact_source,
    "company_default",
  );
  await selectCourseContact(null);
  assert.equal((await workspace()).contact_source, "company_default");
  assert.equal((await workspace()).selected_contact_id, null);
  await selectCourseContact(alternate);

  await sql(
    `update public.organisation_contacts set archived_at = now() where id = ${q(alternate)}`,
  );
  assert.equal(
    (await lecturerBriefing()).fallback_contact.name,
    "Configured contact",
  );
  assert.equal((await workspace()).contact_source, "company_default");
  await sql(
    `update private.course_workspace_settings set contact_id = ${q(foreign)} where run_id = ${q(run)}`,
  );
  assert.equal((await workspace()).contact_source, "company_default");
  assert.equal((await workspace()).contact.name, "Configured contact");

  const cleared = await rpc(
    manager,
    "save_company_dispatch_settings",
    company,
    null,
  );
  assert.equal(cleared.contact_source, "none");
  assert.equal(cleared.contact_id, null);
  assert.equal((await workspace()).contact_source, null);
  assert.equal((await workspace(manager, existingRun)).contact, null);
  assert.equal((await lecturerBriefing()).fallback_contact, null);
  console.log(
    "PASS company contact ambiguity, live default inheritance, role scopes and explicit course precedence",
  );
});
