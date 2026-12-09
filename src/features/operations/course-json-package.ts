/** Versioned, self-contained course exchange. This module owns validation, examples and the downloadable JSON Schema. */
import { z } from "zod";
import { currencyCodes } from "../../lib/currencies.ts";
import { validScheduleIntervals, validZone } from "../../lib/dates.ts";
import {
  courseOfferRateUnitSchema,
  courseTemplatePlanningBudgetSchema,
} from "./course-building-block-schema.ts";

const MiB = 1024 * 1024;
const maximumMaterialBytes = 10 * MiB;
const maximumTotalMaterialBytes = 24 * MiB;
const maximumPackageBytes = 34 * MiB;
const maximumMaterials = 10;
const id = z.uuid();
const instant = z.iso.datetime({ offset: true });
const positiveMoney = z.number().min(0.01).max(9999999999.99).multipleOf(0.01);
const title = z.string().trim().min(1).max(200);
const description = z.string().max(12000);
const portableLocation = z
  .string()
  .max(500)
  .refine((value) => !/(?:[a-z][a-z0-9+.-]*:\/\/|www\.)/i.test(value))
  .describe(
    "Plain-text location. Enter meeting links separately in the destination course.",
  );

const taxonomy = z
  .array(
    z.strictObject({
      kind: z.string().trim().min(1).max(80),
      label_de: z.string().trim().min(1).max(200),
      label_en: z.string().trim().min(1).max(200),
    }),
  )
  .max(50)
  .optional()
  .describe("Matched to the destination taxonomy by kind and both labels.");

const course = z.strictObject({
  title: title.describe("Required course title."),
  description: description.optional(),
  syllabus: z.string().max(30000).optional(),
  prerequisites: z.string().max(8000).optional(),
  exam_required: z.boolean().optional(),
  topics: taxonomy,
  planning_budget: courseTemplatePlanningBudgetSchema
    .nullable()
    .optional()
    .describe(
      "Optional private planning estimate. An offer has its own pricing.",
    ),
});
const deliveryConfig = z.strictObject({
  mode: z.enum(["online", "onsite", "hybrid"]).optional(),
  venue_name: z.string().trim().min(1).max(160).nullable().optional(),
  meeting_platform: z
    .enum(["teams", "zoom", "meet", "webex", "other"])
    .nullable()
    .optional(),
});
const run = z.strictObject({
  time_zone: z
    .string()
    .max(100)
    .refine(validZone)
    .describe("IANA zone such as Europe/Berlin."),
  delivery_type: z.enum(["online", "onsite"]),
  venue: portableLocation.optional(),
  teaching_language: z.enum(["de", "en"]).nullable().optional(),
  exam_required: z.boolean().optional(),
  delivery: z
    .strictObject({
      defaults: deliveryConfig,
      overrides_enabled: z.boolean(),
      overrides: z
        .array(
          z.strictObject({
            starts_at: instant,
            ends_at: instant,
            config: deliveryConfig,
          }),
        )
        .max(60)
        .optional(),
    })
    .nullable()
    .optional()
    .describe(
      "Optional delivery defaults and changes for individual sessions. Select existing venues by name. Meeting credentials stay outside the package.",
    ),
  sessions: z
    .array(
      z.strictObject({
        starts_at: instant,
        ends_at: instant,
      }),
    )
    .min(1)
    .max(60)
    .refine(validScheduleIntervals, {
      message:
        "Every session must end after it starts, and sessions may not overlap.",
    })
    .describe(
      "All teaching sessions. Date-time values require an explicit offset or Z.",
    ),
});
const offer = z
  .strictObject({
    linked_course: z
      .boolean()
      .describe(
        "True creates a linked course and offer. False creates a standalone offer.",
      ),
    title: title.optional(),
    description: description.optional(),
    topics: taxonomy,
    audience: z.enum(["marketplace", "company"]),
    terms: z.string().max(12000).optional(),
    requires_contract: z.boolean().optional(),
    claim_deadline: instant.nullable().optional(),
    publication: z
      .enum(["draft", "published"])
      .optional()
      .describe(
        "Source or requested state. The import review still explicitly authorizes publication.",
      ),
    assignee: z
      .strictObject({ display_name: z.string().trim().min(1).max(200) })
      .nullable()
      .optional()
      .describe(
        "Optional exact display name. Assign only after review, publication and current eligibility checks.",
      ),
    pricing: z
      .strictObject({
        basis: z.enum(["gross", "net"]),
        amount: positiveMoney,
        total_amount: positiveMoney,
        currency: z.enum(currencyCodes),
        rate_unit: courseOfferRateUnitSchema,
        platform_percent: z
          .number()
          .min(0)
          .max(100)
          .multipleOf(0.01)
          .optional(),
      })
      .nullable()
      .optional(),
  })
  .superRefine((entry, context) => {
    if (entry.audience === "marketplace" && !entry.pricing)
      context.addIssue({
        code: "custom",
        path: ["pricing"],
        message: "Marketplace offers require pricing.",
      });
    if (entry.audience === "marketplace" && !entry.terms?.trim())
      context.addIssue({
        code: "custom",
        path: ["terms"],
        message: "Marketplace offers require terms.",
      });
    if (
      entry.audience === "company" &&
      (!entry.linked_course || entry.pricing || entry.requires_contract)
    )
      context.addIssue({
        code: "custom",
        path: ["audience"],
        message:
          "Company-only staffing requires a linked course and has no billing or platform contract.",
      });
    if (
      entry.pricing?.rate_unit === "fixed_total" &&
      entry.pricing.amount !== entry.pricing.total_amount
    )
      context.addIssue({
        code: "custom",
        path: ["pricing", "total_amount"],
        message: "A fixed total must match its rate.",
      });
  });
const materialAccess = {
  audience: z.enum([
    "staff",
    "client",
    "participants",
    "all",
    "job_before",
    "job_after",
  ]),
  category: z.enum(["material", "report"]),
};
const checksum = z.string().regex(/^[0-9a-f]{64}$/);
const materialName = z
  .string()
  .trim()
  .min(1)
  .max(160)
  .refine((value) => !/[/\\\p{Cc}]/u.test(value))
  .refine((value) => !/[\uD800-\uDFFF]/u.test(value));
const materialMime = z.enum([
  "application/pdf",
  "image/png",
  "image/jpeg",
  "image/webp",
  "text/plain",
  "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
  "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
  "application/vnd.openxmlformats-officedocument.presentationml.presentation",
]);
const materialMetadata = {
  ...materialAccess,
  name: materialName,
  sha256: checksum,
  size_bytes: z.number().int().min(1).max(maximumMaterialBytes),
};
const packageMaterial = z.strictObject({
  ...materialMetadata,
  mime_type: materialMime,
  content_base64: z
    .base64()
    .min(4)
    .max(4 * Math.ceil(maximumMaterialBytes / 3)),
});
const portableFields = {
  format: z.literal("luminovia.course"),
  version: z.literal(1),
  organisation_name: z
    .string()
    .trim()
    .min(1)
    .max(200)
    .nullable()
    .optional()
    .describe(
      "Name of an existing destination company. Confirm the association before importing.",
    ),
  course,
  run: run
    .nullable()
    .optional()
    .describe("Omit or use null to import a reusable template only."),
  offer: offer
    .nullable()
    .optional()
    .describe(
      "Optional job details. Publication is selected in the import review.",
    ),
};

/** Cross-field checks apply to both the browser file and the bounded database request. */
function checkPortableLinks(
  input: {
    course: z.input<typeof course>;
    run?: z.input<typeof run> | null;
    offer?: z.input<typeof offer> | null;
    materials?: { audience: string; category: string }[];
  },
  context: z.RefinementCtx,
) {
  if (input.offer && !input.run)
    context.addIssue({
      code: "custom",
      path: ["run"],
      message: "An offer requires a complete schedule.",
    });
  if (
    input.offer?.linked_course === false &&
    (input.course.syllabus?.trim() ||
      input.course.prerequisites?.trim() ||
      input.course.exam_required ||
      input.course.planning_budget ||
      input.run?.exam_required ||
      input.run?.teaching_language ||
      input.run?.delivery)
  )
    context.addIssue({
      code: "custom",
      path: ["offer", "linked_course"],
      message: "Course-specific settings require a linked course.",
    });
  for (const [index, material] of (input.materials ?? []).entries()) {
    const jobFile = isCourseJsonJobFile(material.audience);
    const invalid = jobFile
      ? !input.offer || material.category !== "material"
      : !input.run || input.offer?.linked_course === false;
    if (invalid)
      context.addIssue({
        code: "custom",
        path: ["materials", index, "audience"],
        message: jobFile
          ? "Job attachments require an offer and category material."
          : "Course materials require a linked course.",
      });
  }
}

export function isCourseJsonJobFile(audience: string) {
  return audience === "job_before" || audience === "job_after";
}

export const courseJsonPackageSchema = z
  .strictObject({
    ...portableFields,
    materials: z
      .array(packageMaterial)
      .max(maximumMaterials)
      .optional()
      .describe(
        "Up to 10 embedded course files, 10 MiB each and 24 MiB combined. Use [] for no files.",
      ),
  })
  .superRefine((input, context) => {
    checkPortableLinks(input, context);
    if (
      (input.materials ?? []).reduce(
        (total, item) => total + item.size_bytes,
        0,
      ) > maximumTotalMaterialBytes
    )
      context.addIssue({
        code: "custom",
        path: ["materials"],
        message: "Embedded files exceed 24 MiB in total.",
      });
  });

/** Publish the exchange shapes and the conditional fields JSON Schema can express. */
export function courseJsonPortableSchema() {
  return {
    ...z.toJSONSchema(courseJsonPackageSchema),
    title: "Luminovia course and assignment exchange v1",
    description:
      "A template, scheduled course, or full assignment. Destination lookups, schedule and pricing checks, file hashes and publication are checked by the portal.",
    allOf: [
      {
        if: { required: ["offer"], properties: { offer: { type: "object" } } },
        then: { required: ["run"], properties: { run: { type: "object" } } },
      },
      {
        if: {
          required: ["offer"],
          properties: {
            offer: {
              type: "object",
              properties: { audience: { const: "marketplace" } },
            },
          },
        },
        then: {
          properties: {
            offer: {
              required: ["pricing", "terms"],
              properties: {
                pricing: { type: "object" },
                terms: { minLength: 1 },
              },
            },
          },
        },
      },
    ],
  };
}

export const courseJsonExportResponseSchema = z
  .strictObject({
    ...portableFields,
    materials: z
      .array(
        z
          .strictObject({ ...materialMetadata, id, version_id: id.optional() })
          .refine(
            ({ audience, version_id }) =>
              !isCourseJsonJobFile(audience) || Boolean(version_id),
          ),
      )
      .max(maximumMaterials)
      .optional(),
  })
  .superRefine(checkPortableLinks);

export const courseJsonImportPayloadSchema = z
  .strictObject({
    ...portableFields,
    materials: z
      .array(
        z.strictObject({ ...materialAccess, sha256: checksum, version_id: id }),
      )
      .max(maximumMaterials)
      .optional(),
  })
  .superRefine(checkPortableLinks);

export const courseJsonImportReceiptSchema = z.strictObject({
  template_id: id.nullable(),
  course_run_id: id.nullable(),
  job_id: id.nullable(),
  published: z.boolean(),
});

export type CourseJsonPackage = z.infer<typeof courseJsonPackageSchema>;
export type CourseJsonMaterial = z.infer<typeof packageMaterial>;
export type CourseJsonImportReceipt = z.infer<
  typeof courseJsonImportReceiptSchema
>;

/** Report the location of invalid entries without copying user-authored values into errors. */
export class CourseJsonValidationError extends Error {
  readonly issues: { path: string; message: string }[];

  constructor(issues: { path: string; message: string }[]) {
    super("invalid_course_json");
    this.issues = issues;
  }
}

function parseCourseJson(value: unknown): CourseJsonPackage {
  const result = courseJsonPackageSchema.safeParse(value);
  if (result.success) return result.data;
  throw new CourseJsonValidationError(
    result.error.issues.map(({ path, message }) => ({
      path: path.map(String).join(".") || "$",
      message,
    })),
  );
}

/** Convert the bounded embedded base64 into bytes without passing a data URL to a renderer. */
export function decodeCourseJsonBytes(material: CourseJsonMaterial) {
  const buffer = atob(material.content_base64);
  if (buffer.length !== material.size_bytes)
    throw new CourseJsonValidationError([
      {
        path: "materials",
        message: "The decoded file size differs from size_bytes.",
      },
    ]);
  return Uint8Array.from(buffer, (character) => character.charCodeAt(0));
}

/** Encode binary data in small pieces so files never expand the function argument stack. */
export function encodeCourseJsonBytes(bytes: Uint8Array) {
  const parts: string[] = [];
  for (let i = 0; i < bytes.length; i += 24576)
    parts.push(btoa(String.fromCharCode(...bytes.subarray(i, i + 24576))));
  return parts.join("");
}

export async function courseJsonSha256(bytes: Uint8Array<ArrayBuffer>) {
  const hash = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  return Array.from(hash, (byte) => byte.toString(16).padStart(2, "0")).join(
    "",
  );
}

/** Verify all file lengths and hashes before the upload or creation workflows can start. */
export async function readCourseJsonPackage(file: File) {
  if (file.size === 0 || file.size > maximumPackageBytes)
    throw new CourseJsonValidationError([
      { path: "$", message: "Expected a JSON file of up to 34 MiB." },
    ]);
  let value: unknown;
  try {
    value = JSON.parse(await file.text());
  } catch {
    throw new CourseJsonValidationError([
      { path: "$", message: "The file must contain valid JSON." },
    ]);
  }
  const parsed = parseCourseJson(value);
  for (const [index, material] of (parsed.materials ?? []).entries()) {
    if (
      (await courseJsonSha256(decodeCourseJsonBytes(material))) !==
      material.sha256
    )
      throw new CourseJsonValidationError([
        {
          path: `materials.${index}.sha256`,
          message: "The SHA-256 hash does not match the embedded bytes.",
        },
      ]);
  }
  return parsed;
}

const exampleCourse: CourseJsonPackage = {
  format: "luminovia.course",
  version: 1,
  organisation_name: "Beispiel Lernbetrieb GmbH",
  course: {
    title: "Excel-Grundlagen",
    description: "Einführung in Tabellen und einfache Berechnungen.",
    syllabus: "Tabellen, Formeln und praktische Übungen",
    prerequisites: "Grundkenntnisse am PC",
    exam_required: false,
    topics: [],
    planning_budget: {
      amount: 1200,
      currency: "EUR",
      rate_unit: "fixed_total",
    },
  },
  run: {
    time_zone: "Europe/Berlin",
    delivery_type: "online",
    venue: "",
    teaching_language: "de",
    exam_required: false,
    sessions: [
      {
        starts_at: "2027-10-25T09:00:00+02:00",
        ends_at: "2027-10-25T12:00:00+02:00",
      },
      {
        starts_at: "2027-11-02T09:00:00+01:00",
        ends_at: "2027-11-02T12:00:00+01:00",
      },
    ],
  },
  materials: [
    {
      name: "beispielmaterial.txt",
      mime_type: "text/plain",
      sha256:
        "a3aecf4ad25dccf48ae2a2f38adac001965719d8044f1e40a3229ea6e491626a",
      size_bytes: 31,
      audience: "staff",
      category: "material",
      content_base64: "TWF0ZXJpYWwgenVyIEJlaXNwaWVsc2NodWx1bmcuCg==",
    },
  ],
};

export type CourseJsonExampleKind = "course" | "template" | "offer";

/** Use the same portable envelope for downloads and regression fixtures. */
export function courseJsonExample(
  kind: CourseJsonExampleKind,
): CourseJsonPackage {
  return {
    ...exampleCourse,
    ...(kind === "template" ? { run: null, materials: [] } : {}),
    ...(kind === "offer"
      ? {
          offer: {
            linked_course: true,
            title: exampleCourse.course.title,
            description: exampleCourse.course.description,
            audience: "marketplace",
            terms: "Vorbereitung und Durchführung aller aufgeführten Termine.",
            requires_contract: true,
            claim_deadline: "2027-10-18T18:00:00+02:00",
            publication: "published",
            assignee: { display_name: "Alex Beispiel" },
            pricing: {
              basis: "gross",
              amount: 1200,
              total_amount: 1200,
              currency: "EUR",
              rate_unit: "fixed_total",
              platform_percent: 50,
            },
          },
        }
      : {}),
  };
}
