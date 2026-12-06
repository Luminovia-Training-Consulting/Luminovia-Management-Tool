/** Rehearse the course contact migration against the preceding PostgreSQL schema. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { readFile } from "node:fs/promises";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

const migration = await readFile(
  new URL(
    "../supabase/migrations/20261206111329_backfill_active_course_contacts.sql",
    import.meta.url,
  ),
  "utf8",
);

await withTestDatabase(
  "course_contact_backfill",
  async ({ sql, actor }) => {
    const companyNames = [
      "dispatch",
      "sole",
      "ambiguous",
      "unreachable",
      "cleared",
      "archivedContact",
      "foreignContact",
      "archivedCompany",
    ];
    const companies = Object.fromEntries(
      companyNames.map((name) => [name, randomUUID()]),
    );
    const contacts = {
      default: randomUUID(),
      other: randomUUID(),
      phone: randomUUID(),
      archived: randomUUID(),
      archivedDefault: randomUUID(),
      foreign: randomUUID(),
    };
    const cases = {
      dispatch: { company: "dispatch", expected: [contacts.default, 1] },
      ongoing: {
        company: "sole",
        expected: [contacts.phone, 1],
        schedule: "ongoing",
      },
      blank: {
        company: "sole",
        expected: [contacts.phone, 1],
        existing: [null, 0],
      },
      clearedCourse: {
        company: "sole",
        expected: [null, 4],
        existing: [null, 4],
      },
      explicitCourse: {
        company: "dispatch",
        expected: [contacts.other, 3],
        existing: [contacts.other, 3],
      },
      archivedExplicit: {
        company: "sole",
        expected: [contacts.archived, 2],
        existing: [contacts.archived, 2],
      },
      ended: {
        company: "sole",
        expected: [null, 0],
        existing: [null, 0],
        schedule: "past",
      },
      unscheduled: { company: "sole", schedule: "none" },
      archivedCourse: { company: "sole", archived: true },
      archivedCompany: { company: "archivedCompany" },
      ambiguous: { company: "ambiguous" },
      unreachable: { company: "unreachable" },
      clearedDefault: { company: "cleared" },
      archivedDefault: { company: "archivedContact" },
      wrongOrganisationDefault: { company: "foreignContact" },
    };
    const runs = Object.fromEntries(
      Object.keys(cases).map((name) => [name, randomUUID()]),
    );
    const template = randomUUID();
    const admin = randomUUID();
    const foreign = randomUUID();
    const dates = {
      future: "now() + interval '1 day', now() + interval '2 days'",
      ongoing: "now() - interval '1 hour', now() + interval '1 hour'",
      past: "now() - interval '2 days', now() - interval '1 day'",
    };

    await sql(`
      insert into auth.users(id,email,email_confirmed_at) values
        (${q(admin)},'staff@example.invalid',now()), (${q(foreign)},'foreign@example.invalid',now());
      insert into public.user_roles(user_id,role) values (${q(admin)},'admin'), (${q(foreign)},'client');
      insert into public.organisations(id,name,archived_at) values
        ${companyNames.map((name) => `(${q(companies[name])},${q("Fixture " + name)},${name === "archivedCompany" ? "now()" : "null"})`).join(",")};
      insert into public.client_organisation_memberships(user_id,organisation_id)
        values (${q(foreign)},${q(companies.foreignContact)});
      insert into private.company_premium_settings(organisation_id,enabled) values (${q(companies.sole)},true);
      insert into public.organisation_contacts(id,organisation_id,name,email,phone,archived_at) values
        (${q(contacts.default)},${q(companies.dispatch)},'Dispatch default','dispatch@example.invalid','',null),
        (${q(contacts.other)},${q(companies.dispatch)},'Other staff','other@example.invalid','',null),
        (${q(contacts.phone)},${q(companies.sole)},'Sole reachable','','+49 (40) 123-456',null),
        (${q(contacts.archived)},${q(companies.sole)},'Archived explicit','old@example.invalid','',now()),
        (${q(contacts.foreign)},${q(companies.foreignContact)},'Foreign staff','foreign@example.invalid','',null),
        (${q(randomUUID())},${q(companies.sole)},'Malformed','invalid','+49 office',null),
        (${q(randomUUID())},${q(companies.ambiguous)},'First reachable','first@example.invalid','',null),
        (${q(randomUUID())},${q(companies.ambiguous)},'Second reachable','second@example.invalid','',null),
        (${q(randomUUID())},${q(companies.unreachable)},'No communication details','','',null),
        (${q(randomUUID())},${q(companies.cleared)},'Cleared default','cleared@example.invalid','',null),
        (${q(randomUUID())},${q(companies.archivedContact)},'An alternative','alternative@example.invalid','',null),
        (${q(contacts.archivedDefault)},${q(companies.archivedContact)},'Previously configured','previous@example.invalid','',now()),
        (${q(randomUUID())},${q(companies.archivedCompany)},'Archived company only','archived@example.invalid','',null);
      insert into private.company_dispatch_settings(organisation_id,contact_id) values
        (${q(companies.dispatch)},${q(contacts.default)}), (${q(companies.cleared)},null),
        (${q(companies.archivedContact)},${q(contacts.archivedDefault)}),
        (${q(companies.foreignContact)},${q(contacts.default)});
      insert into public.course_templates(id,title) values (${q(template)},'Fictional training');
      insert into public.course_runs(id,template_id,organisation_id,archived_at) values
        ${Object.entries(cases)
          .map(
            ([name, row]) =>
              `(${q(runs[name])},${q(template)},${q(companies[row.company])},${row.archived ? "now()" : "null"})`,
          )
          .join(",")};
      insert into public.course_sessions(course_run_id,starts_at,ends_at) values
        ${Object.entries(cases)
          .filter(([, row]) => row.schedule !== "none")
          .map(
            ([name, row]) =>
              `(${q(runs[name])},${dates[row.schedule ?? "future"]})`,
          )
          .join(",")};
      insert into private.course_workspace_settings(run_id,contact_id,version) values
        ${Object.entries(cases)
          .filter(([, row]) => row.existing)
          .map(
            ([
              name,
              {
                existing: [contact, version],
              },
            ]) =>
              `(${q(runs[name])},${contact ? q(contact) : "null"},${version})`,
          )
          .join(",")};
    `);

    await sql(migration);
    const settings = () =>
      sql(`
      select jsonb_object_agg(run_id,jsonb_build_array(contact_id,version))::text
      from private.course_workspace_settings
    `).then(JSON.parse);
    const expected = Object.fromEntries(
      Object.entries(cases)
        .filter(([, row]) => row.expected)
        .map(([name, { expected }]) => [runs[name], expected]),
    );
    assert.deepEqual(await settings(), expected);

    const workspace = `select public.course_workspace(${q(runs.ongoing)})::text`;
    const staffView = JSON.parse(await actor(admin, workspace));
    assert.equal(staffView.selected_contact_id, contacts.phone);
    assert.equal(staffView.contact.phone, "+49 (40) 123-456");
    await assert.rejects(actor(foreign, workspace), /42501/);

    const auditCount = () =>
      sql(`
      select count(*) from private.administration_activity
      where action='course.contact_changed'
    `);
    const auditBeforeRetry = await auditCount();
    await sql(migration);
    assert.deepEqual(await settings(), expected);
    assert.equal(await auditCount(), auditBeforeRetry);
    console.log(
      "PASS course-contact backfill, scoped workspace read and idempotent audit",
    );
  },
  { migrationsThrough: "20261206103500" },
);
