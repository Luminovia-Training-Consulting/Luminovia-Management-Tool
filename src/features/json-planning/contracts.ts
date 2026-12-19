/** Versioned editable planning packages shared by the browser and the API catalogue. */
import { z } from "zod";
import { currencyCodes } from "../../lib/currencies.ts";
import { validScheduleIntervals, validZone } from "../../lib/dates.ts";
import { courseTemplatePlanningBudgetSchema } from "../operations/course-building-block-schema.ts";

const uuid = z.uuid();
const title = z.string().trim().min(1).max(200);
const time = z.iso.datetime({ offset: true });
const description = z.string().max(12000);
const zone = z.string().min(1).max(100);
const ianaZone = zone.refine(validZone, {
  message: "Use a valid IANA time zone.",
});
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
const validIntervals = intervals.refine(validScheduleIntervals, {
  message:
    "Every session must end after it starts, and sessions may not overlap.",
});
const topics = z.array(uuid).max(50);
const catalogueRevision = z.string().regex(/^[0-9a-f]{64}$/);
const jobRevision = z.number().int().min(1);
const reasonSchema = z
  .string()
  .trim()
  .max(2000)
  .refine((value) => value.length === 0 || value.length >= 5, {
    message: "Reason must be at least 5 characters when provided.",
  })
  .optional();
const companyFields = {
  name: title,
  country: z.string().max(100).nullable(),
  time_zone: zone,
  industry: z.string().max(120),
  city: z.string().max(120),
  tags: z.array(z.string().max(60)).max(20),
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
      time_zone: ianaZone,
      delivery_type: delivery,
      venue: z.string().max(500),
      teaching_language: z.enum(["de", "en"]).nullable(),
      exam_required: z.boolean(),
      sessions: validIntervals,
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
const nonEmpty = (patch: Record<string, unknown>) =>
  Object.keys(patch).length > 0;
const nonEmptyMessage = { message: "Provide at least one field to change." };
export const catalogueSnapshotSchema = z.strictObject({
  kind: catalogueKindSchema,
  id: uuid,
  revision: catalogueRevision,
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
  revision: z.union([jobRevision, catalogueRevision]),
});
export const recordChangePackage = z.strictObject({
  format,
  version,
  kind: z.union([catalogueKindSchema, z.literal("job")]),
  target: recordId.strict(),
  changes: values.refine(nonEmpty, nonEmptyMessage),
  reason: reasonSchema,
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
    envelope.kind === "job" ? jobRevision : catalogueRevision;
  nativeRevision.parse(envelope.target.revision);
  return { ...envelope, changes: schema.parse(envelope.changes) };
}

/** Provide a per-entry-point downloadable schema with the complete property list. */
export function recordPackageSchema(kind: JsonRecordKind) {
  const patchSchema = kind === "job" ? jobPatchSchema : cataloguePatches[kind];
  return z.strictObject({
    format,
    version,
    target: z.strictObject({
      id: uuid.describe("Use the existing target ID from the portal download."),
      revision: kind === "job" ? jobRevision : catalogueRevision,
    }),
    kind: z.literal(kind),
    changes: (patchSchema as unknown as z.ZodObject<z.ZodRawShape>).refine(
      nonEmpty,
      nonEmptyMessage,
    ),
    reason: reasonSchema,
  });
}

export const calendarScopeSchema = z.enum([
  "personal",
  "availability",
  "global",
]);
export type JsonCalendarScope = z.infer<typeof calendarScopeSchema>;
const commonCalendarWriteFields = {
  starts_at: time,
  ends_at: time,
  time_zone: zone,
};
const personalWriteFields = z
  .strictObject({
    title,
    description: z.string().max(12000),
    meeting_url: z.string().max(2000),
    ...commonCalendarWriteFields,
  })
  .partial();
const availabilityWriteFields = z
  .strictObject({
    kind: z.string().min(1).max(60),
    notes: z.string().max(12000),
    share_with_management: z.boolean(),
    ...commonCalendarWriteFields,
  })
  .partial();
const globalWriteFields = z
  .strictObject({
    title,
    description: z.string().max(12000),
    link_url: z.string().max(2000),
    ...commonCalendarWriteFields,
  })
  .partial();
const calendarVersion = z.number().int().min(1);
const personalOperationSchema = z.discriminatedUnion("action", [
  z.strictObject({
    action: z.literal("create"),
    values: personalWriteFields,
  }),
  z.strictObject({
    action: z.literal("update"),
    id: uuid,
    expected_version: calendarVersion,
    values: personalWriteFields,
  }),
  z.strictObject({
    action: z.literal("delete"),
    id: uuid,
    expected_version: calendarVersion,
  }),
]);
const availabilityOperationSchema = z.discriminatedUnion("action", [
  z.strictObject({
    action: z.literal("create"),
    values: availabilityWriteFields,
  }),
  z.strictObject({
    action: z.literal("update"),
    id: uuid,
    expected_version: calendarVersion,
    values: availabilityWriteFields,
  }),
  z.strictObject({
    action: z.literal("delete"),
    id: uuid,
    expected_version: calendarVersion,
  }),
]);
const globalOperationSchema = z.discriminatedUnion("action", [
  z.strictObject({
    action: z.literal("create"),
    values: globalWriteFields,
  }),
  z.strictObject({
    action: z.literal("update"),
    id: uuid,
    expected_version: calendarVersion,
    values: globalWriteFields,
  }),
  z.strictObject({
    action: z.enum(["publish", "unpublish", "archive", "recover"]),
    id: uuid,
    expected_version: calendarVersion,
  }),
]);
export const calendarCommandsSchema = z.discriminatedUnion("scope", [
  z.strictObject({
    format: z.literal("luminovia.calendar.commands"),
    version,
    scope: z.literal("personal"),
    operations: z.array(personalOperationSchema).min(1).max(100),
  }),
  z.strictObject({
    format: z.literal("luminovia.calendar.commands"),
    version,
    scope: z.literal("availability"),
    operations: z.array(availabilityOperationSchema).min(1).max(100),
  }),
  z.strictObject({
    format: z.literal("luminovia.calendar.commands"),
    version,
    scope: z.literal("global"),
    operations: z.array(globalOperationSchema).min(1).max(100),
  }),
]);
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
