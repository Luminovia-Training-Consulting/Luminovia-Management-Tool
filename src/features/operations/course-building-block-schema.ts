/** Shared validation for course authoring, reviewed job previews and provenance. */
import { currencyCodes } from "../../lib/currencies.ts";
import { z } from "zod";

export const courseRecordId = z.uuid();
const id = courseRecordId;
const dateTime = z.iso.datetime({ offset: true });
const sourceRevision = z.string().regex(/^[a-f0-9]{64}$/);
const templateFields = {
  title: z.string().trim().min(1).max(200),
  description: z.string().max(12000),
};

export const courseTemplateFormSchema = z.object({
  ...templateFields,
  syllabus: z.string().max(30000),
  prerequisites: z.string().max(8000),
  topic_ids: z.array(z.string()),
  exam_required: z.boolean().optional(),
  archived: z.boolean(),
});

const amount = z.number().min(0.01).max(9999999999.99).multipleOf(0.01);
export const courseOfferRateUnitSchema = z.enum([
  "per_day",
  "per_teaching_unit",
  "per_hour",
  "fixed_total",
]);
export const templateTeachingUnitMinutes = 45;

/** A template's optional planning estimate is separate from signed and accepted offers. */
export const courseTemplatePlanningBudgetSchema = z.strictObject({
  amount,
  currency: z.enum(currencyCodes),
  rate_unit: courseOfferRateUnitSchema
    .optional()
    .describe(
      "Pricing basis. An omitted unit is a fixed total; template teaching units are 45 minutes.",
    ),
});
export type CourseTemplatePlanningBudget = z.infer<
  typeof courseTemplatePlanningBudgetSchema
>;

export const courseTemplatePayloadSchema = z.strictObject({
  owner_organisation_id: id.nullable().optional(),
  title: templateFields.title.regex(/[^ ]/),
  description: templateFields.description.nullable().optional(),
  syllabus: z.string().nullable().optional(),
  prerequisites: z.string().nullable().optional(),
  topic_ids: z
    .array(id)
    .optional()
    .describe(
      "Up to 50 distinct topic identifiers. Duplicate identifiers are collapsed.",
    ),
  exam_required: z.boolean().optional(),
  planning_budget: courseTemplatePlanningBudgetSchema.nullable().optional(),
  archived: z.boolean().nullable().optional().meta({ default: false }),
});

const courseRunFields = {
  source_revision: sourceRevision,
  course_run_id: id,
  template_id: id,
  title: z.string(),
  description: z.string(),
  syllabus: z.string(),
  prerequisites: z.string(),
  organisation_id: id.nullable(),
  customer_name: z.string(),
  company_only_course: z.boolean().optional(),
  has_company_lecturers: z.boolean().optional(),
  delivery_type: z.enum(["online", "onsite"]),
  location: z.string(),
  time_zone: z.string(),
  topic_ids: z.array(id),
  sessions: z.array(
    z.strictObject({
      source_course_session_id: id,
      starts_at: dateTime,
      ends_at: dateTime,
    }),
  ),
};

export const courseRunJobDefaultsSchema = z.union([
  z.strictObject({
    ...courseRunFields,
    building_block_id: id,
    building_block_source_id: id,
  }),
  z.strictObject({
    ...courseRunFields,
    building_block_id: z.null(),
    building_block_source_id: z.null(),
  }),
]);
export type CourseRunJobDefaults = z.infer<typeof courseRunJobDefaultsSchema>;

export const jobBuildingBlockReferenceSchema = z
  .strictObject({ template_id: id, building_block_id: id, source_id: id })
  .nullable();
export type JobBuildingBlockSource = NonNullable<
  z.infer<typeof jobBuildingBlockReferenceSchema>
>;

export const courseOfferCurrencySchema = z.enum(currencyCodes);
const commonOfferFields = {
  source_revision: sourceRevision,
  title: templateFields.title
    .regex(/\S/)
    .optional()
    .describe("Marketplace title. Omit to use the course template title."),
  description: templateFields.description
    .optional()
    .describe(
      "Marketplace description. Omit to use the course template description. An empty string clears the listing description.",
    ),
  capacity: z
    .literal(1)
    .optional()
    .describe("The offer covers the complete schedule for one lecturer."),
  terms: z.string().max(10000).optional(),
  status: z
    .enum(["draft", "published"])
    .nullable()
    .optional()
    .meta({ default: "draft" }),
  claim_deadline: dateTime.nullable().optional(),
};

const offerFields = {
  ...commonOfferFields,
  currency: courseOfferCurrencySchema,
  rate_unit: courseOfferRateUnitSchema,
  requires_contract: z.boolean().optional().meta({ default: true }),
  own_lecturers_only: z.literal(false).optional(),
};
const internalOfferPayload = z.strictObject({
  ...commonOfferFields,
  own_lecturers_only: z.literal(true),
});
export const courseOfferPublicationPreviewSchema = z.strictObject({
  version: z.int().positive(),
  audience: z.enum(["marketplace", "company"]),
  billable: z.boolean(),
  eligible: z.boolean(),
  ready: z.boolean(),
  content_ready: z.boolean().optional(),
  fully_staffed: z.boolean().optional(),
});
const commissionOfferPayload = z.strictObject({
  ...offerFields,
  gross_amount: amount,
  gross_total_amount: amount,
  platform_share_per_teaching_day: z
    .number()
    .min(0)
    .max(9999999999.99)
    .multipleOf(0.01)
    .optional(),
  platform_share_fixed_total: z
    .number()
    .nonnegative()
    .multipleOf(0.01)
    .optional(),
});
const legacyNetOfferPayload = z.strictObject({
  ...offerFields,
  amount,
  total_amount: amount,
});
export type CourseRunOfferPayload =
  | z.input<typeof commissionOfferPayload>
  | z.input<typeof legacyNetOfferPayload>
  | z.input<typeof internalOfferPayload>;

const runJobFields = { p_course_run_id: id, p_client_id: id };
export const createCourseRunJobRequestSchema = z.union([
  z.strictObject({
    ...runJobFields,
    p_payload: commissionOfferPayload,
    p_platform_percent: z
      .number()
      .min(0)
      .max(100)
      .multipleOf(0.01)
      .nullable()
      .optional(),
  }),
  z.strictObject({
    ...runJobFields,
    p_payload: legacyNetOfferPayload,
    p_platform_percent: z.literal(50).nullable().optional(),
  }),
  z.strictObject({
    ...runJobFields,
    p_payload: internalOfferPayload,
    p_platform_percent: z.null().optional(),
  }),
]);
