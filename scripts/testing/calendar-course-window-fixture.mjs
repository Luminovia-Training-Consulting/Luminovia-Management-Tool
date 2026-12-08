/** Shared fictional courses for direct SQL and native PostgREST calendar checks. */
import { randomUUID } from "node:crypto";
import { quoteSql as q } from "./database.mjs";

export const courseCalendarWindow = {
  p_from: "2091-03-25T00:00:00Z",
  p_to: "2091-03-27T00:00:00Z",
};

/** Prepare overlapping, boundary, and hidden sessions without bypassing write triggers. */
export function courseCalendarFixture(clientId) {
  const company = randomUUID(),
    other = randomUUID();
  const shared = randomUUID(),
    own = randomUUID(),
    topic = randomUUID();
  const runs = Array.from({ length: 248 }, () => ({
    id: randomUUID(),
    template: shared,
    organisation: null,
    published: true,
    archived: false,
  }));
  const run = (template, organisation, published = true, archived = false) => {
    const row = {
      id: randomUUID(),
      template,
      organisation,
      published,
      archived,
    };
    runs.push(row);
    return row.id;
  };
  const ownRun = run(own, company);
  const ownSharedRun = run(shared, company);
  const otherRun = run(shared, other);
  run(own, company, false);
  run(own, company, true, true);
  const beforeRun = run(own, company);
  const afterRun = run(own, company);
  const session = (course, from, to) => ({
    id: randomUUID(),
    course,
    from,
    to,
  });
  const sessions = runs
    .slice(0, -2)
    .map(({ id }) =>
      session(id, "2091-03-25T14:00:00Z", "2091-03-25T15:00:00Z"),
    );
  const overlapping = session(
    ownRun,
    "2091-03-24T23:30:00Z",
    "2091-03-25T00:30:00Z",
  );
  sessions.push(
    overlapping,
    session(beforeRun, "2091-03-24T23:00:00Z", courseCalendarWindow.p_from),
    session(afterRun, courseCalendarWindow.p_to, "2091-03-27T01:00:00Z"),
  );
  const values = (rows) => rows.map((row) => `(${row.join(",")})`).join(",");
  const runIds = runs.map(({ id }) => q(id)).join(",");
  return {
    adminIds: runs
      .filter(
        ({ id, published, archived }) =>
          published && !archived && id !== beforeRun && id !== afterRun,
      )
      .map(({ id }) => id)
      .sort(),
    companyIds: [ownRun, ownSharedRun].sort(),
    ownRun,
    ownSharedRun,
    otherRun,
    unownedRun: runs[0].id,
    topic,
    overlapping: overlapping.id,
    revoke: `delete from public.client_organisation_memberships
            where user_id=${q(clientId)} and organisation_id=${q(company)}`,
    seed: `begin;
          insert into public.organisations(id,name) values
            (${q(company)},'Fictional calendar company'),(${q(other)},'Fictional other company');
          insert into public.client_organisation_memberships(user_id,organisation_id)
            values (${q(clientId)},${q(company)});
          insert into public.course_templates(id,title,owner_organisation_id) values
            (${q(shared)},'Fictional shared template',null),(${q(own)},'Fictional owned template',${q(company)});
          insert into public.topics(id,label_de,label_en,kind)
            values (${q(topic)},${q(`Kalender ${topic}`)},'Fictional calendar topic','topic');
          insert into public.course_template_topics(template_id,topic_id) values (${q(own)},${q(topic)});
          insert into public.course_runs(id,template_id,organisation_id,published,archived_at)
            values ${values(
              runs.map(
                ({ id, template, organisation, published, archived }) => [
                  q(id),
                  q(template),
                  organisation ? q(organisation) : "null",
                  published,
                  archived ? "now()" : "null",
                ],
              ),
            )};
          insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
            values ${values(sessions.map(({ id, course, from, to }) => [q(id), q(course), q(from), q(to)]))};
          commit;`,
    cleanup: `begin;
          delete from public.course_sessions where course_run_id in (${runIds});
          delete from public.course_runs where id in (${runIds});
          delete from public.client_organisation_memberships where user_id=${q(clientId)} and organisation_id=${q(company)};
          delete from public.course_templates where id in (${q(own)},${q(shared)});
          delete from public.topics where id=${q(topic)};
          delete from public.organisations where id in (${q(company)},${q(other)});
          commit;`,
  };
}
