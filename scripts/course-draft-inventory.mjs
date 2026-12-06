/** Compare a private portal inventory to business-verified calendar bookings without network access or writes to portal data. */
import { readFile, open } from "node:fs/promises";
import { pathToFileURL } from "node:url";
import { z } from "zod";

const reference = z.string().trim().min(1);
const instant = z.iso.datetime({ offset: true });
const interval = z
  .object({ starts_at: instant, ends_at: instant })
  .refine(
    ({ starts_at, ends_at }) => Date.parse(starts_at) < Date.parse(ends_at),
    "End must be after start",
  );
const datedRecord = {
  id: reference,
  organisation_id: reference.nullable(),
  title: reference,
  sessions: z.array(interval),
};
const inventoryInput = z
  .object({
    calendar_window: interval,
    organisations: z.array(z.object({ id: reference, name: reference })),
    portal: z.array(
      z.object({
        ...datedRecord,
        kind: z.enum(["course", "assignment"]),
        state: z.enum(["draft", "booked", "other"]),
        course_id: reference.nullable(),
      }),
    ),
    bookings: z.array(
      z.object({
        ...datedRecord,
        state: z.enum(["confirmed", "unverified", "cancelled"]),
      }),
    ),
  })
  .superRefine(({ organisations, portal, bookings }, context) => {
    for (const [table, records] of Object.entries({
      organisations,
      portal,
      bookings,
    })) {
      const seen = new Set();
      records.forEach(({ id }, index) => {
        if (seen.has(id))
          context.addIssue({
            code: "custom",
            path: [table, index, "id"],
            message: "Duplicate ID",
          });
        seen.add(id);
      });
    }
  });

/** An exact match needs a known company, a complete reviewed time window, and every distinct session interval. */
function evidenceKey(record, organisationIds, window) {
  if (
    !organisationIds.has(record.organisation_id) ||
    record.sessions.length === 0
  )
    return null;
  const intervals = record.sessions.map(({ starts_at, ends_at }) => [
    Date.parse(starts_at),
    Date.parse(ends_at),
  ]);
  if (
    intervals.some(
      ([start, end]) =>
        start < Date.parse(window.starts_at) ||
        end > Date.parse(window.ends_at),
    )
  )
    return null;
  const keys = intervals.map(([start, end]) => `${start}/${end}`).sort();
  if (new Set(keys).size !== keys.length) return null;
  return JSON.stringify([
    record.organisation_id,
    record.title.normalize("NFKC").toLowerCase().replace(/\s+/gu, " "),
    keys,
  ]);
}

/** Index only complete schedule evidence. No title-only, partial-block, or fuzzy match is considered exact. */
function indexRecords(records, keyFor) {
  const index = new Map();
  for (const record of records) {
    const key = keyFor(record);
    if (!key) continue;
    if (!index.has(key)) index.set(key, []);
    index.get(key).push(record);
  }
  return index;
}

/** Linked courses and assignments form one review entry for duplicate detection. */
function portalGroup(record) {
  if (record.kind === "course") return `course:${record.id}`;
  return record.course_id
    ? `course:${record.course_id}`
    : `assignment:${record.id}`;
}

/** Classify review evidence without recommending deletions or assuming that a calendar event is a booking. */
export function compareCourseDrafts(source) {
  const input = inventoryInput.parse(source);
  const companyIds = new Set(input.organisations.map(({ id }) => id));
  const keyFor = (record) =>
    evidenceKey(record, companyIds, input.calendar_window);
  const portalByEvidence = indexRecords(input.portal, keyFor);
  const calendarByEvidence = indexRecords(input.bookings, keyFor);
  const drafts = input.portal
    .filter(({ state }) => state === "draft")
    .map((record) => {
      const key = keyFor(record);
      const calendar = calendarByEvidence.get(key) ?? [];
      const confirmed = calendar.filter(({ state }) => state === "confirmed");
      const related = portalByEvidence.get(key) ?? [];
      let evidence = "incomplete_or_outside_calendar_window";
      if (key) {
        const competingPortal = new Set(related.map(portalGroup)).size > 1;
        if (competingPortal || confirmed.length > 1)
          evidence = "multiple_exact_candidates";
        else if (confirmed.length === 1)
          evidence = related.some(({ state }) => state === "booked")
            ? "exact_booking_already_booked"
            : "one_exact_confirmed_booking";
        else if (calendar.length)
          evidence = "calendar_match_needs_booking_verification";
        else evidence = "no_exact_calendar_match";
      }
      return {
        portal_id: record.id,
        kind: record.kind,
        course_id: record.course_id,
        organisation_id: record.organisation_id,
        title: record.title,
        evidence,
        calendar_candidates: calendar.map(({ id, state }) => ({ id, state })),
        portal_candidates: related.map(({ id, kind, state }) => ({
          id,
          kind,
          state,
        })),
      };
    });
  const bookings_without_exact_portal_entry = input.bookings
    .filter((record) => {
      return (
        record.state === "confirmed" && !portalByEvidence.has(keyFor(record))
      );
    })
    .map(({ id, organisation_id, title, sessions }) => ({
      id,
      organisation_id,
      title,
      sessions,
    }));
  return {
    calendar_window: input.calendar_window,
    totals: {
      organisations: input.organisations.length,
      portal_records: input.portal.length,
      drafts: drafts.length,
      verified_calendar_bookings: input.bookings.filter(
        ({ state }) => state === "confirmed",
      ).length,
      bookings_without_exact_portal_entry:
        bookings_without_exact_portal_entry.length,
    },
    organisations: input.organisations,
    drafts,
    bookings_without_exact_portal_entry,
  };
}

/** Write the private report only to a newly created owner-readable file. */
async function main() {
  const [input, output, ...extra] = process.argv.slice(2);
  if (!input || !output || extra.length)
    throw new Error(
      "usage: node scripts/course-draft-inventory.mjs <private-input.json> <new-private-output.json>",
    );
  const source = JSON.parse(await readFile(input, "utf8"));
  const report = compareCourseDrafts(source);
  const handle = await open(output, "wx", 0o600);
  try {
    await handle.writeFile(`${JSON.stringify(report, null, 2)}\n`);
  } finally {
    await handle.close();
  }
  console.log(
    `Compared ${report.totals.drafts} draft records with ${report.totals.verified_calendar_bookings} verified bookings.`,
  );
}

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(process.argv[1]).href
) {
  main().catch((error) => {
    if (error instanceof z.ZodError)
      console.error(
        `Invalid inventory fields: ${error.issues.map(({ path }) => path.join(".")).join(", ")}`,
      );
    else if (error instanceof SyntaxError)
      console.error("The inventory must be valid JSON.");
    else if (error.code === "EEXIST")
      console.error("The report already exists. Choose a new output file.");
    else if (error.code) console.error(`Inventory file error (${error.code}).`);
    else console.error(error.message);
    process.exitCode = 1;
  });
}
