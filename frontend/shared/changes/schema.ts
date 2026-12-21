/** Shared runtime and OpenAPI shapes for permission-scoped assignment amendments. */
import { currencyCodes } from "../courses/currencies.ts";
import { z } from "zod";

const uuid = z.string().uuid(),
  instant = z.string().datetime({ offset: true });
// The same shape compares current assignment data with an immutable proposal;
// redacted prices remain null rather than being guessed or coerced to zero.
const snapshotSchema = z.object({
  claim_id: uuid,
  job_id: uuid,
  course_run_id: uuid.nullable(),
  lecturer_id: uuid,
  title: z.string(),
  time_zone: z.string(),
  delivery_type: z.enum(["online", "onsite"]),
  location: z.string(),
  location_hidden: z.boolean().optional(),
  scope: z.string(),
  amount: z.number().nullable(),
  total_amount: z.number().nullable(),
  currency: z.enum(currencyCodes).nullable(),
  rate_unit: z
    .enum(["per_day", "per_hour", "per_teaching_unit", "fixed_total"])
    .nullable(),
  terms: z.string().nullable(),
  cancel: z.boolean(),
  sessions: z.array(z.object({ starts_at: instant, ends_at: instant })),
});
const sharedScheduleSchema = z.object({
  required: z.number().int().min(1).max(20),
  accepted: z.number().int().min(0).max(20),
  state: z.enum(["awaiting_consent", "ready", "blocked", "applied"]),
});
const retirementSessionSchema = z.object({
  session_id: uuid,
  starts_at: instant,
  ends_at: instant,
});
const retirementCandidatesSchema = z.array(
  retirementSessionSchema.extend({
    proposed_total_amount: z.number().nonnegative(),
  }),
);
const customerPriceSchema = z.object({
  amount: z.number(),
  total_amount: z.number(),
  currency: z.enum(currencyCodes),
  rate_unit: z.enum([
    "per_day",
    "per_hour",
    "per_teaching_unit",
    "fixed_total",
  ]),
});
export const assignmentChangeSchema = z.object({
  id: uuid,
  claim_id: uuid,
  requester_id: uuid,
  lecturer_id: uuid,
  reason: z.string(),
  status: z.enum([
    "draft",
    "submitted",
    "awaiting_response",
    "accepted",
    "rejected",
    "withdrawn",
    "applied",
  ]),
  version: z.number().int().positive(),
  original: snapshotSchema,
  proposed: snapshotSchema,
  can_price: z.boolean(),
  customer_view: z.boolean().optional(),
  requested_by_customer: z.boolean().optional(),
  review_mode: z.literal("management").optional(),
  can_review: z.boolean().optional(),
  can_approve: z.boolean().optional(),
  customer_price: z
    .object({
      original: customerPriceSchema.nullable(),
      proposed: customerPriceSchema.nullable(),
    })
    .nullable()
    .optional(),
  commissioned: z.boolean().optional(),
  schedule_editable: z.boolean().optional(),
  shared_schedule_only: z.boolean().optional(),
  lecturer_name: z.string().nullable().optional(),
  shared_commercial_editable: z.boolean().optional(),
  shared_schedule: sharedScheduleSchema.nullable().optional(),
  retire_session_id: uuid.nullable().optional(),
  retired_session: retirementSessionSchema.nullable().optional(),
  retirement_candidates: retirementCandidatesSchema.optional(),
  can_direct_fee_correct: z.boolean().optional(),
  direct_fee_correction: z.boolean().optional(),
  can_direct_schedule_correct: z.boolean().optional(),
  direct_schedule_correction: z.boolean().optional(),
  can_edit: z.boolean(),
  can_submit: z.boolean(),
  awaiting_coordination: z.boolean().optional(),
  can_coordinate: z.boolean().optional(),
  can_respond: z.boolean(),
  awaits_location_disclosure: z.boolean().optional(),
  can_apply: z.boolean(),
  can_apply_direct_correction: z.boolean().optional(),
  applied_as_correction: z.boolean().optional(),
  can_withdraw: z.boolean(),
  manager_approved: z.boolean(),
  lecturer_approved: z.boolean(),
  created_at: instant,
  updated_at: instant,
  applied_at: instant.nullable(),
  events: z.array(
    z.object({
      action: z.string(),
      actor_name: z.string(),
      note: z.string(),
      created_at: instant,
    }),
  ),
});
/** Compact case cards keep the full snapshots and decisions in the detail RPC. */
export const assignmentChangeCaseCursorSchema = z.object({
  at: instant,
  id: uuid,
});
const assignmentChangeCaseSchema = assignmentChangeSchema
  .pick({
    id: true,
    claim_id: true,
    status: true,
    reason: true,
    created_at: true,
    review_mode: true,
  })
  .extend({
    original: snapshotSchema.pick({
      job_id: true,
      title: true,
      time_zone: true,
    }),
    proposed: snapshotSchema.pick({ cancel: true }),
    lecturer_name: z.string().nullable(),
    shared_schedule_only: z.boolean(),
    shared_schedule: sharedScheduleSchema.nullable(),
    awaiting_coordination: z.boolean(),
  });
export const assignmentChangeCasePageSchema = z.object({
  items: z.array(assignmentChangeCaseSchema).max(40),
  next_cursor: assignmentChangeCaseCursorSchema.nullable(),
});
export type AssignmentChangeCaseCursor = z.infer<
  typeof assignmentChangeCaseCursorSchema
>;
export type AssignmentChangeCasePage = z.infer<
  typeof assignmentChangeCasePageSchema
>;
export const candidateSchema = z.object({
  claim_id: uuid,
  title: z.string(),
  lecturer_name: z.string(),
  time_zone: z.string(),
  can_price: z.boolean(),
  customer_view: z.boolean().optional(),
  company_change_editable: z.boolean().optional(),
  company_source_version: z.number().int().positive().nullish(),
  customer_price: customerPriceSchema.nullable().optional(),
  commissioned: z.boolean(),
  schedule_editable: z.boolean().optional(),
  shared_schedule_only: z.boolean().optional(),
  shared_commercial_editable: z.boolean().optional(),
  retirement_candidates: retirementCandidatesSchema.optional(),
  can_direct_fee_correct: z.boolean().optional(),
  can_direct_schedule_correct: z.boolean().optional(),
  current: snapshotSchema,
});
export type AssignmentChange = z.infer<typeof assignmentChangeSchema>;
export type ChangeCandidate = z.infer<typeof candidateSchema>;
export type AssignmentSnapshot = z.infer<typeof snapshotSchema>;

export const assignmentChangeActions = [
  "submit",
  "coordinate",
  "accept",
  "reject",
  "withdraw",
  "apply",
  "apply_direct_correction",
] as const;
export type AssignmentChangeAction = (typeof assignmentChangeActions)[number];
