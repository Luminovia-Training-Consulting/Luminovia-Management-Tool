/** Readiness wire shapes shared by the browser and the internal OpenAPI contract. */
import { z } from "zod";

const instant = z.string().datetime({ offset: true });
export const readinessReceiptSchema = z.string().uuid();
const uuid = readinessReceiptSchema;
// Keep direct links local and reject backslashes, whitespace and control characters.
// eslint-disable-next-line no-control-regex
const localPath = z.string().regex(/^\/(?!\/)[^\\\s\x00-\x20\x7f]*$/);
const requirementFlags = {
  materials_required: z.boolean(),
  customer_required: z.boolean(),
  contact_required: z.boolean(),
  agreement_required: z.boolean(),
  instructions_required: z.boolean(),
};
const instructions = z.string().max(20000);
const readinessMeetingUrl = z
  .string()
  .trim()
  .max(2000)
  .regex(
    /^$|^https:\/\/[A-Za-z0-9](?:[A-Za-z0-9.-]*[A-Za-z0-9])?(?::[0-9]{1,5})?(?:[/?#][^\s<>"\\]*)?$/,
  )
  .describe(
    "An HTTPS URL without credentials and with an optional port from 1 to 65535. An empty string clears the override.",
  );
const clearedInstant = z.union([instant, z.literal(""), z.null()]);

export const readinessSettingsInputSchema = z.strictObject({
  ...requirementFlags,
  instructions,
  meeting_url: readinessMeetingUrl,
  preparation_deadline: clearedInstant,
});
export const readinessTaskInputSchema = z.strictObject({
  title: z.string().trim().min(1).max(500),
  responsible_user_id: uuid,
  required: z.boolean(),
  due_at: clearedInstant,
  archived: z.boolean(),
});

const readinessSettingsSchema = z.object({
  version: z.number().int().nonnegative(),
  ...requirementFlags,
  instructions,
  instruction_version: z.number().int().positive(),
  meeting_url: z.string(),
  preparation_deadline: instant.nullable(),
  sessions_confirmed: z.boolean(),
});
const readinessTaskSchema = z.object({
  id: uuid,
  title: z.string(),
  required: z.boolean(),
  responsible_user_id: uuid,
  responsible_name: z.string(),
  due_at: instant.nullable(),
  completed_at: instant.nullable(),
  version: z.number().int().positive(),
  can_complete: z.boolean(),
});
const readinessCheckCode = z.enum([
  "lecturer",
  "agreement",
  "qualification",
  "materials",
  "delivery",
  "customer",
  "contact",
  "sessions",
  "instructions",
  "access",
  "teaching_outline",
  "exam",
  "tasks",
]);
const readinessResponsible = z.enum([
  "management",
  "company",
  "lecturer",
  "assignee",
]);

/** Small dashboard projection for one own confirmed assignment and its next check. */
export const dashboardNextCoursePreparationSchema = z
  .object({
    id: uuid,
    step: z
      .object({ code: readinessCheckCode, responsible: readinessResponsible })
      .nullable(),
  })
  .nullable();

const readinessSchema = z.object({
  id: uuid,
  title: z.string(),
  organisation_name: z.string().nullable(),
  time_zone: z.string(),
  delivery_type: z.enum(["online", "onsite"]),
  venue: z.string(),
  meeting_url: z.string(),
  starts_at: instant.nullable(),
  ends_at: instant.nullable(),
  status: z.enum(["ready", "attention_required", "blocked", "completed"]),
  percentage: z.number().min(0).max(100),
  applicable_count: z.number().int().positive(),
  completed_count: z.number().int().nonnegative(),
  can_manage: z.boolean(),
  can_acknowledge: z.boolean(),
  company_platform: z.boolean().optional(),
  company_preparation: z.boolean().optional(),
  effective_deadline: instant.nullable().optional(),
  staffed: z.boolean().optional(),
  access_checks: z
    .array(
      z.object({
        id: uuid,
        display_name: z.string(),
        access_key: z
          .string()
          .regex(/^[0-9a-f]{32}$/)
          .nullable(),
        prepared: z.boolean(),
      }),
    )
    .optional(),
  prepared_days: z
    .array(
      z.object({
        lecturer_id: uuid,
        display_name: z.string(),
        day: z.string().date(),
        schedule_key: z.string().regex(/^[0-9a-f]{32}$/),
        prepared: z.boolean(),
      }),
    )
    .optional(),
  teaching_outlines: z
    .array(
      z.object({
        lecturer_id: uuid,
        display_name: z.string(),
        revision: z.number().int().nonnegative(),
        can_upload: z.boolean(),
        document: z.object({ version_id: uuid, name: z.string() }).nullable(),
      }),
    )
    .optional(),
  exam_decision: z
    .object({
      version: z.number().int().nonnegative(),
      state: z.enum(["undecided", "required", "prepared", "none"]),
      can_confirm_none: z.boolean(),
    })
    .nullish(),
  exam_preparation: z
    .object({
      version: z.number().int().nonnegative(),
      lecturers: z.array(
        z.object({ id: uuid, display_name: z.string(), prepared: z.boolean() }),
      ),
    })
    .nullish(),
  settings: readinessSettingsSchema,
  checks: z.array(
    z.object({
      code: readinessCheckCode,
      applicable: z.boolean(),
      complete: z.boolean(),
      blocking: z.boolean(),
      responsible: readinessResponsible,
      href: localPath.nullable(),
    }),
  ),
  tasks: z.array(readinessTaskSchema),
  lecturers: z.array(
    z.object({ id: uuid, display_name: z.string(), acknowledged: z.boolean() }),
  ),
  responsible_people: z.array(
    z.object({
      id: uuid,
      display_name: z.string(),
      acknowledged: z.boolean().optional(),
    }),
  ),
  documents: z.array(z.object({ id: uuid, name: z.string(), job_id: uuid })),
  jobs: z.array(z.object({ id: uuid, title: z.string() })),
  as_of: instant,
});
export type CourseReadiness = z.infer<typeof readinessSchema>;
export type TeachingOutline = NonNullable<
  CourseReadiness["teaching_outlines"]
>[number];
export type ReadinessTask = z.infer<typeof readinessTaskSchema>;
export type ReadinessSettings = z.infer<typeof readinessSettingsSchema>;
export const readinessListSchema = z.array(readinessSchema).max(250);

/** Review cards need progress and due dates, without the detail's private records. */
const readinessOverviewItem = readinessSchema
  .pick({
    id: true,
    title: true,
    organisation_name: true,
    time_zone: true,
    starts_at: true,
    ends_at: true,
    as_of: true,
    status: true,
    percentage: true,
    completed_count: true,
    applicable_count: true,
  })
  .extend({
    preparation_deadline: instant.nullable(),
    is_mine: z.boolean(),
    checks: z.array(
      z.object({
        code: readinessCheckCode,
        applicable: z.boolean(),
        complete: z.boolean(),
        responsible: readinessResponsible,
      }),
    ),
  })
  .strict();
export type ReadinessOverviewItem = z.infer<typeof readinessOverviewItem>;
export const readinessOverviewSchema = z.array(readinessOverviewItem).max(250);
export const courseCardReadinessLimit = 24;
const courseCardReadinessSchema = readinessSchema.pick({
  id: true,
  title: true,
  percentage: true,
  completed_count: true,
  applicable_count: true,
});
export type CourseCardReadiness = z.infer<typeof courseCardReadinessSchema>;
export const courseCardReadinessListSchema = z
  .array(courseCardReadinessSchema)
  .max(courseCardReadinessLimit);

export type SettingsInput = z.infer<typeof readinessSettingsInputSchema>;
export type TaskInput = z.infer<typeof readinessTaskInputSchema>;

/** Keep older server responses readable during rollout while displaying only current course-start requirements. */
export function isCourseStartCheck(code: string) {
  return (
    code === "delivery" ||
    code === "instructions" ||
    code === "sessions" ||
    code === "contact" ||
    code === "access" ||
    code === "teaching_outline" ||
    code === "exam"
  );
}
