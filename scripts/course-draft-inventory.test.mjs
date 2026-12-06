/** Exercise conservative draft classification using fictional bookings and no service credentials. */
import assert from "node:assert/strict";
import { mkdtemp, readFile, rm, stat, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import test from "node:test";
import { compareCourseDrafts } from "./course-draft-inventory.mjs";

const session = {
  starts_at: "2031-02-01T08:00:00Z",
  ends_at: "2031-02-01T12:00:00Z",
};
const later = {
  starts_at: "2031-02-02T08:00:00Z",
  ends_at: "2031-02-02T12:00:00Z",
};
const course = {
  id: "course-one",
  course_id: null,
  organisation_id: "firm-one",
  title: "Course title",
  sessions: [session, later],
  kind: "course",
  state: "draft",
};
const booking = {
  id: "booking-one",
  organisation_id: "firm-one",
  title: "COURSE  TITLE",
  sessions: [
    later,
    {
      starts_at: "2031-02-01T09:00:00+01:00",
      ends_at: "2031-02-01T13:00:00+01:00",
    },
  ],
  state: "confirmed",
};

/** A complete synthetic portal and independently reviewed calendar window. */
function inventory(portal, bookings) {
  return {
    calendar_window: {
      starts_at: "2031-01-01T00:00:00Z",
      ends_at: "2032-01-01T00:00:00Z",
    },
    organisations: [{ id: "firm-one", name: "Fictional Training" }],
    portal,
    bookings,
  };
}

test("matches every interval in either time representation and associates linked portal rows", () => {
  const assignment = {
    ...course,
    id: "assignment-one",
    course_id: course.id,
    kind: "assignment",
    state: "booked",
  };
  const report = compareCourseDrafts(
    inventory([course, assignment], [booking]),
  );
  assert.equal(report.drafts[0].evidence, "exact_booking_already_booked");
  assert.deepEqual(
    report.drafts[0].portal_candidates.map(({ id }) => id),
    [course.id, assignment.id],
  );
  assert.equal(report.bookings_without_exact_portal_entry.length, 0);
});

test("keeps partial schedules, unverified bookings and competing offers separate", () => {
  const partial = { ...booking, id: "partial", sessions: [session] };
  const result = compareCourseDrafts(
    inventory([course], [partial, { ...booking, state: "unverified" }]),
  );
  assert.equal(
    result.drafts[0].evidence,
    "calendar_match_needs_booking_verification",
  );
  assert.equal(result.bookings_without_exact_portal_entry[0].id, partial.id);
  assert.equal(
    compareCourseDrafts(inventory([course], [partial])).drafts[0].evidence,
    "no_exact_calendar_match",
  );
  assert.equal(
    compareCourseDrafts(
      inventory([course, { ...course, id: "separate-course" }], [booking]),
    ).drafts[0].evidence,
    "multiple_exact_candidates",
  );
  assert.equal(
    compareCourseDrafts(
      inventory([{ ...course, organisation_id: null }], [booking]),
    ).drafts[0].evidence,
    "incomplete_or_outside_calendar_window",
  );
});

test("writes a private report once without logging customer names or overwriting input", async () => {
  const directory = await mkdtemp(join(tmpdir(), "portal-inventory-"));
  try {
    const source = join(directory, "source.json");
    const report = join(directory, "report.json");
    await writeFile(source, JSON.stringify(inventory([course], [booking])), {
      mode: 0o600,
    });
    const binary = new URL("./course-draft-inventory.mjs", import.meta.url);
    const command = (...args) =>
      spawnSync(process.execPath, [binary.pathname, ...args], {
        encoding: "utf8",
      });
    const first = command(source, report);
    assert.equal(first.status, 0, first.stderr);
    assert.doesNotMatch(first.stdout, /Fictional Training/);
    assert.equal((await stat(report)).mode & 0o777, 0o600);
    const saved = await readFile(report, "utf8");
    assert.equal(
      JSON.parse(saved).drafts[0].evidence,
      "one_exact_confirmed_booking",
    );
    assert.equal(command(source, report).status, 1);
    assert.equal(await readFile(report, "utf8"), saved);
    assert.equal(command(source, source).status, 1);
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
});
