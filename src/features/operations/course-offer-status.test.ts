// @vitest-environment node
/** Lock down course grouping for publication, claim availability and mixed offers. */
import { describe, expect, it } from "vitest";
import type { CourseRun } from "./data";
import { classifyCourseOffer, needsOwnAllocation } from "./course-offer-status";

const now = Date.parse("2026-12-03T08:00:00Z");
const firstSession = { starts_at: "2026-12-04T08:00:00Z" };
type Job = NonNullable<CourseRun["jobs"]>[number];
const run: CourseRun = {
  id: "run",
  template_id: "template",
  organisation_id: "organisation",
  time_zone: "Europe/Berlin",
  delivery_type: "online",
  venue: "",
  published: true,
  archived_at: null,
  course_sessions: [
    { id: "session", ...firstSession, ends_at: "2026-12-04T09:00:00Z" },
  ],
};

function offer(status: string, details: Partial<Job> = {}): Job {
  return {
    id: status,
    title: "Fictional teaching offer",
    status,
    first_session: [firstSession],
    ...details,
  };
}

describe("classifyCourseOffer", () => {
  it("keeps a published, scheduled course without an offer in preparation", () => {
    expect(classifyCourseOffer(run, now)).toBe("noOffer");
    expect(classifyCourseOffer({ ...run, jobs: [offer("draft")] }, now)).toBe(
      "draftOffer",
    );
  });

  it("groups an available offer before filled and draft offers on the same course", () => {
    const jobs = [offer("draft"), offer("filled"), offer("published")];
    expect(classifyCourseOffer({ ...run, published: false, jobs }, now)).toBe(
      "openOffer",
    );
    expect(classifyCourseOffer({ ...run, jobs: jobs.slice(0, 2) }, now)).toBe(
      "filledOffer",
    );
  });

  it("keeps a confirmed internal allocation in drafts until publication", () => {
    const job = offer("draft", {
      job_claims: [{ status: "confirmed", profiles: null }],
    });
    expect(classifyCourseOffer({ ...run, jobs: [job] }, now)).toBe(
      "draftOffer",
    );
    expect(
      classifyCourseOffer(
        { ...run, jobs: [{ ...job, status: "filled" }] },
        now,
      ),
    ).toBe("filledOffer");
  });

  it.each([
    offer("published", { claim_deadline: "2026-12-03T08:00:00Z" }),
    offer("published", {
      first_session: [{ starts_at: "2026-12-03T08:00:00Z" }],
    }),
    offer("published", { first_session: [] }),
    offer("cancelled"),
  ])("puts unavailable offers in history and exposes any new draft", (job) => {
    expect(classifyCourseOffer({ ...run, jobs: [job] }, now)).toBe(
      "closedOffer",
    );
    expect(
      classifyCourseOffer({ ...run, jobs: [job, offer("draft")] }, now),
    ).toBe("draftOffer");
  });

  it("keeps archived runs in the archive even when a published offer is open", () => {
    expect(
      classifyCourseOffer(
        {
          ...run,
          archived_at: "2026-12-01T00:00:00Z",
          jobs: [offer("published")],
        },
        now,
      ),
    ).toBe("archivedRun");
  });
});

it("avoids one allocation read per unrelated offer but checks sparse or matching projections", () => {
  const base = offer("filled");
  expect(needsOwnAllocation(base, "me")).toBe(true);
  expect(needsOwnAllocation({ ...base, own_claim: [] }, "me")).toBe(false);
  expect(
    needsOwnAllocation({ ...base, own_claim: [{ lecturer_id: "me" }] }, "me"),
  ).toBe(true);
  const claim = { status: "confirmed", profiles: null };
  expect(needsOwnAllocation({ ...base, job_claims: [claim] }, "me")).toBe(true);
  expect(
    needsOwnAllocation(
      { ...base, job_claims: [{ ...claim, lecturer_id: "other" }] },
      "me",
    ),
  ).toBe(false);
  expect(
    needsOwnAllocation(
      { ...base, job_claims: [{ ...claim, lecturer_id: "me" }] },
      "me",
    ),
  ).toBe(true);
  expect(
    needsOwnAllocation(
      {
        ...base,
        job_claims: [{ ...claim, lecturer_id: "me", status: "cancelled" }],
      },
      "me",
    ),
  ).toBe(false);
});
