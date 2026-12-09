/** Exact read-only projection of an authorised offer, company dispatch view or own confirmed assignment. */
import type { z } from "zod";
import type { Claim } from "../../lib/types";
import type { jobSchema } from "./discovery-schema";
type VisibleJob = z.infer<typeof jobSchema>;
export type VisibleAllocation = Pick<
  Claim,
  | "amount"
  | "total_amount"
  | "currency"
  | "rate_unit"
  | "terms"
  | "assignment_sessions"
>;

/** Keep the projection deliberately separate from the staff portable package and its private sources. */
export function assignmentView(
  job: VisibleJob,
  allocation: VisibleAllocation | null,
) {
  const personal = job.dispatch_only ? null : allocation;
  const terms = personal ?? job;
  const sessions = personal
    ? personal.assignment_sessions.filter(({ released_at }) => !released_at)
    : job.job_sessions;
  return {
    format: "luminovia.assignment.view",
    version: 1,
    assignment: {
      id: job.id,
      title: job.title,
      description: job.description,
      status: job.status,
      scope: personal ? "assigned" : job.dispatch_only ? "company" : "offer",
      ...(job.customer_name && !job.customer_hidden
        ? { organisation_name: job.customer_name }
        : {}),
      time_zone: job.time_zone,
      delivery_type: job.delivery_summary?.mode ?? job.delivery_type,
      ...(job.delivery_summary
        ? {
            locations: job.delivery_summary.locations.map(
              ({ city, country }) => ({ city, country }),
            ),
          }
        : job.location
          ? { location: job.location }
          : {}),
      sessions: sessions.map(({ starts_at, ends_at }) => ({
        starts_at,
        ends_at,
      })),
      ...(!job.dispatch_only && terms.terms ? { terms: terms.terms } : {}),
      ...(job.claim_deadline && !personal && !job.dispatch_only
        ? { claim_deadline: job.claim_deadline }
        : {}),
      ...(!job.dispatch_only && terms.total_amount !== null
        ? {
            compensation: {
              amount: terms.amount,
              total_amount: terms.total_amount,
              currency: terms.currency,
              rate_unit: terms.rate_unit,
            },
          }
        : {}),
    },
  };
}
