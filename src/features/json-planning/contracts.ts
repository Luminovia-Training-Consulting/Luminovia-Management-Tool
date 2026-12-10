/** Versioned editable planning packages shared by the browser and the API catalogue. */
import { z } from "zod";
import { currencyCodes } from "../../lib/currencies.ts";
import { courseTemplatePlanningBudgetSchema } from "../operations/course-building-block-schema.ts";

const uuid = z.uuid();
const title = z.string().trim().min(1).max(200);
const time = z.iso.datetime({ offset: true });
const description = z.string().max(12000);
const zone = z.string().min(1).max(100);
const money = z.number().min(0).max(9999999999.99).multipleOf(0.01);
const rate = z.enum([
  "per_hour",
  "per_teaching_unit",
  "per_day",
  "fixed_total",
]);
const delivery = z.enum(["online", "onsite"]);
const intervals = z
  .array(z.strictObject({ starts_at: time, ends_at: time }))
  .min(1)
  .max(60);
const topics = z.array(uuid).max(100);
const companyFields = {
  name: title,
  country: z.string().max(100).nullable(),
  time_zone: zone,
  industry: z.string().max(120),
  city: z.string().max(120),
  tags: z.array(z.string().max(100)).max(30),
  private_notes: z.string().max(12000),
  archived: z.boolean(),
  assignment_customer_visibility: z.strictObject({
    mode: z.enum([
      "inherit",
      "scheduled",
      "on_confirmation",
      "management_only",
    ]),
    lead_hours: z.number().int().min(0).max(8760),
  }),
};

export const jobPatchSchema = z
  .strictObject({
    title,
    description,
    location: z.string().max(500),
    time_zone: zone,
    delivery_type: delivery,
    status: z.enum(["draft", "published", "archived"]),
    terms: z.string().trim().min(1).max(12000),
    amount: money,
    total_amount: money,
    gross_amount: money,
    gross_total_amount: money,
    platform_share_per_teaching_day: money
      .nullable()
      .describe(
        "Exact platform amount per local teaching day on an eligible unaccepted offer. A null value from a percentage-priced snapshot leaves that mode in place.",
      ),
    currency: z.enum(currencyCodes),
    rate_unit: rate,
    sessions: intervals,
    claim_deadline: time.nullable(),
    requires_contract: z.boolean(),
    topic_ids: topics,
  })
  .partial();

const cataloguePatches = {
  company: z.strictObject(companyFields).partial(),
  company_lms: z
    .strictObject({
      active: z.boolean(),
      entitled: z.boolean(),
      delegated: z.boolean(),
    })
    .partial(),
  lecturer: z
    .strictObject({
      display_name: title,
      locale: z.enum(["de", "en"]),
      time_zone: zone,
      expertise_topic_ids: topics,
    })
    .partial(),
  course_template: z
    .strictObject({
      title,
      description,
      syllabus: z.string().max(30000),
      prerequisites: z.string().max(8000),
      exam_required: z.boolean(),
      topic_ids: topics,
      owner_organisation_id: uuid.nullable(),
      planning_budget: courseTemplatePlanningBudgetSchema.nullable(),
      archived: z.boolean(),
    })
    .partial(),
  course_run: z
    .strictObject({
      template_id: uuid,
      organisation_id: uuid.nullable(),
      time_zone: zone,
      delivery_type: delivery,
      venue: z.string().max(500),
      teaching_language: z.enum(["de", "en"]).nullable(),
      exam_required: z.boolean(),
      sessions: intervals,
      archived: z.boolean(),
    })
    .partial(),
} as const;

export const catalogueKindSchema = z.enum([
  "company",
  "company_lms",
  "lecturer",
  "course_template",
  "course_run",
]);
export type JsonCatalogueKind = z.infer<typeof catalogueKindSchema>;
export type JsonRecordKind = JsonCatalogueKind | "job";

const values = z.record(z.string(), z.json());
export const catalogueSnapshotSchema = z.strictObject({
  kind: catalogueKindSchema,
  id: uuid,
  revision: z.string().min(1).max(200),
  editable: z.array(z.string()),
  values,
});

export const jobEditSnapshotSchema = z.object({
  job_id: uuid,
  version: z.number().int().min(0),
  assignment_id: uuid.nullable(),
  can_edit_compensation: z.boolean(),
  can_edit_gross: z.boolean(),
  compensation_cap: z
    .object({
      amount: z.number().nonnegative(),
      total_amount: z.number().nonnegative(),
      currency: z.string().regex(/^[A-Z]{3}$/),
    })
    .nullable()
    .optional(),
  fields: values,
});
export const jobEditReceiptSchema = z.object({
  job_id: uuid,
  version: z.number().int().min(0),
  assignment_id: uuid.nullable(),
  amendment_id: uuid.nullable(),
});

const format = z.literal("luminovia.record.change");
const version = z.literal(1);
const recordId = z.object({
  id: uuid,
  revision: z.union([z.number().int().min(0), z.string().min(1).max(200)]),
});
export const recordChangePackage = z.strictObject({
  format,
  version,
  kind: z.union([catalogueKindSchema, z.literal("job")]),
  target: recordId.strict(),
  changes: values,
  reason: z.string().trim().max(2000).optional(),
});

export type JsonRecordPackage = z.infer<typeof recordChangePackage>;
export type JsonJobSnapshot = z.infer<typeof jobEditSnapshotSchema>;

/** Export only writable fields from a same-installation record snapshot. */
export function editableJobValues(snapshot: JsonJobSnapshot) {
  const keys = Object.keys(jobPatchSchema.shape);
  const protectedAcceptedFields = [
    "currency",
    "time_zone",
    "delivery_type",
    "requires_contract",
    "topic_ids",
    "platform_share_per_teaching_day",
  ];
  return Object.fromEntries(
    Object.entries(snapshot.fields).filter(([key, value]) => {
      if (!keys.includes(key)) return false;
      if (snapshot.assignment_id && protectedAcceptedFields.includes(key))
        return false;
      if (key === "status") return value === "draft" || value === "published";
      if (
        (key === "amount" || key === "total_amount") &&
        !snapshot.can_edit_compensation
      )
        return false;
      if (
        (key === "currency" || key === "rate_unit") &&
        !snapshot.can_edit_compensation &&
        !snapshot.can_edit_gross
      )
        return false;
      if (
        (key === "gross_amount" || key === "gross_total_amount") &&
        !snapshot.can_edit_gross
      )
        return false;
      const field =
        jobPatchSchema.shape[key as keyof typeof jobPatchSchema.shape];
      return field.safeParse(value).success;
    }),
  );
}

/** Validate the selected record's patch and the native revision type before RPC dispatch. */
export function readRecordPackage(input: unknown) {
  const envelope = recordChangePackage.parse(input);
  const schema =
    envelope.kind === "job" ? jobPatchSchema : cataloguePatches[envelope.kind];
  const nativeRevision =
    envelope.kind === "job" ? z.number().int().min(0) : z.string().min(1);
  nativeRevision.parse(envelope.target.revision);
  return { ...envelope, changes: schema.parse(envelope.changes) };
}

/** Provide a per-entry-point downloadable schema with the complete property list. */
export function recordPackageSchema(kind: JsonRecordKind) {
  return z.strictObject({
    format,
    version,
    target: z.strictObject({
      id: uuid.describe("Use the existing target ID from the portal download."),
      revision: kind === "job" ? z.number().int().min(0) : z.string().min(1),
    }),
    kind: z.literal(kind),
    changes: kind === "job" ? jobPatchSchema : cataloguePatches[kind],
    reason: z.string().trim().max(2000).optional(),
  });
}

export const calendarScopeSchema = z.enum([
  "personal",
  "availability",
  "global",
]);
export type JsonCalendarScope = z.infer<typeof calendarScopeSchema>;
const calendarWriteFields = {
  title,
  description: z.string().max(12000),
  meeting_url: z.string().max(2000),
  link_url: z.string().max(2000),
  starts_at: time,
  ends_at: time,
  time_zone: zone,
  kind: z.string().min(1).max(60),
  notes: z.string().max(12000),
  share_with_management: z.boolean(),
};
const calendarOperationSchema = z.strictObject({
  action: z.enum([
    "create",
    "update",
    "delete",
    "publish",
    "unpublish",
    "archive",
    "recover",
  ]),
  id: uuid.optional(),
  expected_version: z.number().int().min(1).optional(),
  values: z.strictObject(calendarWriteFields).partial().optional(),
});
export const calendarCommandsSchema = z
  .strictObject({
    format: z.literal("luminovia.calendar.commands"),
    version,
    scope: calendarScopeSchema,
    operations: z.array(calendarOperationSchema).min(1).max(100),
  })
  .superRefine(({ scope, operations }, context) => {
    for (const [index, command] of operations.entries()) {
      const creates = command.action === "create";
      const writes = creates || command.action === "update";
      const invalidIdentity = creates
        ? command.id !== undefined || command.expected_version !== undefined
        : !command.id || command.expected_version === undefined;
      const invalidScope =
        scope === "global"
          ? command.action === "delete"
          : !["create", "update", "delete"].includes(command.action);
      if (invalidIdentity || invalidScope || writes !== Boolean(command.values))
        context.addIssue({
          code: "custom",
          path: ["operations", index],
          message: "Invalid identity, scope or values for this action.",
        });
    }
  });
export const calendarSnapshotSchema = z.object({
  format: z.literal("luminovia.calendar.snapshot"),
  version,
  scope: calendarScopeSchema,
  items: z.array(values),
});
export const calendarReceiptSchema = z.object({
  scope: calendarScopeSchema,
  results: z.array(
    z.object({
      action: z.string(),
      id: uuid,
      version: z.number().int().nullable().optional(),
    }),
  ),
});

export type JsonCalendarPackage = z.infer<typeof calendarCommandsSchema>;
