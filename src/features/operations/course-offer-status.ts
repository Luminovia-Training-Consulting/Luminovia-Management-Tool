/** Keep the course's publication flag separate from the linked teaching offers. */
import type { CourseRun } from "./data";

type CourseOffer = NonNullable<CourseRun["jobs"]>[number];

export type CourseOfferGroup =
  | "noOffer"
  | "draftOffer"
  | "openOffer"
  | "filledOffer"
  | "closedOffer"
  | "archivedRun";

/** An internal draft can already have an assigned lecturer without being visible in discovery. */
export function hasConfirmedAssignment({ status, job_claims }: CourseOffer) {
  return (
    status === "filled" ||
    job_claims?.some((claim) => claim.status === "confirmed") === true
  );
}

/** A published offer stops accepting claims at its deadline or first session. */
export function isCourseOfferOpen(
  { status, claim_deadline, first_session }: CourseOffer,
  now: number,
) {
  return (
    status === "published" &&
    (!claim_deadline || Date.parse(claim_deadline) > now) &&
    // An omitted session projection carries no schedule information. An empty
    // projection confirms there is no session available for the offer.
    (!first_session || Date.parse(first_session[0]?.starts_at ?? "") > now)
  );
}

/** Group a run once, giving a live opening priority over filled or draft offers. */
export function classifyCourseOffer(
  run: CourseRun,
  now: number,
): CourseOfferGroup {
  if (run.archived_at) return "archivedRun";
  const jobs = run.jobs ?? [];
  if (jobs.some((job) => isCourseOfferOpen(job, now))) return "openOffer";
  if (jobs.some((job) => job.status !== "draft" && hasConfirmedAssignment(job)))
    return "filledOffer";
  if (jobs.some(({ status }) => status === "draft")) return "draftOffer";
  return jobs.length ? "closedOffer" : "noOffer";
}
