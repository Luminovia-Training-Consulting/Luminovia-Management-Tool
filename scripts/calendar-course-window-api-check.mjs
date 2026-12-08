/** Compares the real REST embeds with the authenticated GET cursor RPC. */
import assert from "node:assert/strict";
import { withApiFixture } from "./testing/api.mjs";
import {
  courseCalendarFixture,
  courseCalendarWindow,
} from "./testing/calendar-course-window-fixture.mjs";

// Old PostgREST embeds do not order the nested arrays. Compare by stable identities.
const ordered = (rows) =>
  rows.map((row) => ({
    ...row,
    course_sessions: row.course_sessions.toSorted((a, b) =>
      a.id.localeCompare(b.id),
    ),
    course_templates: row.course_templates && {
      ...row.course_templates,
      course_template_topics:
        row.course_templates.course_template_topics.toSorted((a, b) =>
          (a.topics?.id ?? "").localeCompare(b.topics?.id ?? ""),
        ),
    },
  }));

await withApiFixture(async ({ actor, checked, defer, sql }) => {
  const admin = await actor("calendar-course-admin", "admin");
  const client = await actor("calendar-course-company", "client");
  const lecturer = await actor("calendar-course-lecturer", "lecturer");
  const fixture = courseCalendarFixture(client.id);
  defer(() => sql(fixture.cleanup));
  await sql(fixture.seed);

  const previous = (who, start) =>
    checked(
      who.client
        .from("course_runs")
        .select(
          "id,template_id,organisation_id,course_sessions!inner(id,starts_at,ends_at)," +
            "course_templates(title,course_template_topics(topics(id,label_de,label_en))),organisations(name)",
        )
        .eq("published", true)
        .is("archived_at", null)
        .lt("course_sessions.starts_at", courseCalendarWindow.p_to)
        .gt("course_sessions.ends_at", courseCalendarWindow.p_from)
        .order("id")
        .range(start, start + 249),
      "Previous direct calendar REST shape",
    );
  const page = (who, after) =>
    checked(
      who.client.rpc(
        "calendar_course_runs",
        {
          ...courseCalendarWindow,
          p_after_id: after,
        },
        { get: true },
      ),
      "Authenticated calendar GET cursor",
    );

  const first = await page(admin);
  const second = await page(admin, first.next_after);
  assert.equal(first.items.length, 250);
  assert.equal(first.next_after, first.items.at(-1).id);
  assert.equal(second.items.length, 1);
  assert.equal(second.next_after, null);
  assert.deepEqual(ordered(first.items), ordered(await previous(admin, 0)));
  assert.deepEqual(ordered(second.items), ordered(await previous(admin, 250)));
  assert.deepEqual(
    [...first.items, ...second.items].map(({ id }) => id),
    fixture.adminIds,
  );

  const company = await page(client);
  assert.equal(company.next_after, null);
  assert.deepEqual(
    company.items.map(({ id }) => id),
    fixture.companyIds,
  );
  assert.deepEqual(ordered(company.items), ordered(await previous(client, 0)));
  assert.deepEqual((await page(lecturer)).items, await previous(lecturer, 0));
  assert.deepEqual((await page(lecturer)).items, []);
  await sql(fixture.revoke);
  assert.deepEqual(await page(client), { items: [], next_after: null });
});
console.log(
  "PASS Course calendar GET pages preserve scoped and nullable PostgREST embeds",
);
