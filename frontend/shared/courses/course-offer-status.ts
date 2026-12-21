/** Keep the course's publication flag separate from the linked teaching offers. */
export interface CourseOffer {
  id: string;
  title: string;
  status: string;
  company_internal?: boolean;
  claim_deadline?: string | null;
  first_session?: { starts_at: string }[];
  capacity?: number;
  own_claim?: { lecturer_id: string }[];
  job_claims?: {
    status: string;
    lecturer_id?: string;
    profiles: { display_name: string } | null;
  }[];
}

export type CourseOfferGroup =
  | "noOffer"
  | "draftOffer"
  | "openOffer"
  | "filledOffer"
  | "closedOffer"
  | "archivedRun";

/** An internal draft can already have an assigned lecturer without being visible in discovery. */
export function hasConfirmedAssignment({
  status,
  job_claims,
  own_claim,
}: CourseOffer) {
  if (job_claims)
    return job_claims.some(({ status }) => status === "confirmed");
  return Boolean(own_claim?.length) || status === "filled";
}

/** Skip individual allocation reads only when the course already excludes
 * a confirmed claim. Older projections may omit assignments or lecturer IDs. */
export function needsOwnAllocation(offer: CourseOffer, actor: string) {
  if (offer.own_claim !== undefined)
    return offer.own_claim.some(({ lecturer_id }) => lecturer_id === actor);
  return (
    offer.job_claims?.some(
      ({ status, lecturer_id }) =>
        status === "confirmed" && (!lecturer_id || lecturer_id === actor),
    ) ?? true
  );
}

/** A published offer stops accepting claims at its deadline or first session. */
export function isCourseOfferOpen(offer: CourseOffer, now: number) {
  const { status, claim_deadline, first_session, capacity, job_claims } = offer;
  const filled = hasConfirmedAssignment(offer);
  const remaining = filled
    ? (capacity ?? 1) -
      (job_claims?.filter(({ status }) => status === "confirmed").length ?? 1)
    : (capacity ?? 1);
  return (
    status === "published" &&
    remaining > 0 &&
    (!claim_deadline || Date.parse(claim_deadline) > now) &&
    // An omitted session projection carries no schedule information. An empty
    // projection confirms there is no session available for the offer.
    (!first_session || Date.parse(first_session[0]?.starts_at ?? "") > now)
  );
}

/** Group a run once, giving a live opening priority over filled or draft offers. */
export function classifyCourseOffer<
  T extends { archived_at: string | null; jobs?: CourseOffer[] },
>(run: T, now: number): CourseOfferGroup {
  if (run.archived_at) return "archivedRun";
  const jobs = run.jobs ?? [];
  if (jobs.some((job) => isCourseOfferOpen(job, now))) return "openOffer";
  if (jobs.some((job) => job.status !== "draft" && hasConfirmedAssignment(job)))
    return "filledOffer";
  if (jobs.some(({ status }) => status === "draft")) return "draftOffer";
  return jobs.length ? "closedOffer" : "noOffer";
}
