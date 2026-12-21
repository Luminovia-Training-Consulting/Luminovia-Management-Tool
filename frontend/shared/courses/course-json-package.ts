/** Versioned, self-contained course exchange. This module owns validation, examples and the downloadable JSON Schema. */
import { z } from "zod";
import { currencyCodes } from "./currencies.ts";
import { validScheduleIntervals, validZone } from "./dates.ts";
import { scheduledRateQuote } from "./scheduled-rate.ts";
import { trainingComponentSchema } from "./training-commercial-types.ts";
import {
  courseOfferRateUnitSchema,
  courseTemplatePlanningBudgetSchema,
  templateTeachingUnitMinutes,
} from "./course-building-block-schema.ts";

const MiB = 1024 * 1024;
const maximumMaterialBytes = 10 * MiB;
export const maximumTotalMaterialBytes = 24 * MiB;
export const maximumCourseJsonPackageBytes = 34 * MiB;
const maximumMaterials = 10;
const id = z.uuid();
const instant = z.iso.datetime({ offset: true });
const positiveMoney = z.number().min(0.01).max(9999999999.99).multipleOf(0.01);
const title = z.string().trim().min(1).max(200);
const description = z.string().max(12000);
export const courseJsonLocationSchema = z
  .string()
  .max(500)
  .refine(
    (value) =>
      !/(?:[a-z][a-z0-9+.-]*:\/\/|www\.|\b(?:https?|ftp|file|data|mailto|tel):|\b(?:password|passwort|kennwort|passcode|zugangscode|access[\s_-]*code|meeting[\s_-]*id|api[\s_-]*key|token|pin)\b\s*[:=]|\b(?:passcode|zugangscode|access[\s_-]*code|meeting[\s_-]*id|pin)\b\s+[0-9])/i.test(
        value,
      ),
    {
      message: "Use a public venue description without access links or codes.",
    },
  )
  .describe(
    "Plain-text public location. Enter meeting links and codes in the destination course.",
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
  venue: courseJsonLocationSchema.optional(),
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
const portableSession = z.strictObject({
  starts_at: instant,
  ends_at: instant,
});
const componentRate = z.string().regex(/^[0-9]{1,10}(\.[0-9]{1,2})?$/);
const portableTrainingComponent = trainingComponentSchema
  .omit({ session_rates: true })
  .strict()
  .extend({
    customer_rate: componentRate,
    agreed_rate: componentRate.optional(),
    quantity: z
      .string()
      .regex(/^[0-9]{1,10}(\.[0-9]{1,3})?$/)
      .optional(),
    session_rates: z
      .array(portableSession.extend({ rate: componentRate }))
      .max(60)
      .optional(),
  })
  .superRefine((entry, context) => {
    const agreed =
      entry.treatment === "custom" || entry.treatment === "fixed_platform";
    const manual = ["kilometre", "night", "agreed_quantity"].includes(
      entry.basis,
    );
    if (agreed !== (entry.agreed_rate !== undefined))
      context.addIssue({
        code: "custom",
        path: ["agreed_rate"],
        message:
          "Only a custom or fixed platform allocation requires an agreed rate.",
      });
    if (manual !== (entry.quantity !== undefined))
      context.addIssue({
        code: "custom",
        path: ["quantity"],
        message: "Enter a quantity for mileage, nights or agreed quantity.",
      });
    if ((agreed || manual || entry.session_rates) && !entry.reason.trim())
      context.addIssue({
        code: "custom",
        path: ["reason"],
        message: "A reason is required for a manual value or a session rate.",
      });
    if (
      entry.session_rates &&
      (entry.kind !== "on_site" || entry.basis !== "physical_session" || agreed)
    )
      context.addIssue({
        code: "custom",
        path: ["session_rates"],
        message:
          "Session rates apply to on-site allowances charged per physical session.",
      });
  });
const portableTrainingComponents = z
  .strictObject({
    configuration: z.strictObject({
      unit_minutes: z.number().int().min(1).max(1440),
      components: z.array(portableTrainingComponent).min(1).max(24),
    }),
    unpaid_breaks: z
      .array(
        portableSession.extend({ minutes: z.number().int().nonnegative() }),
      )
      .max(60),
    physical_sessions: z.array(portableSession).max(60),
  })
  .describe(
    "Optional finance-authorised training components. Each per-session choice uses the exact start and end instead of installation-local IDs.",
  );

/** An exported assignment identifies its lecturer by portable display name. */
const portableAssignee = z.strictObject({
  display_name: z.string().trim().min(1).max(200),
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
    location: courseJsonLocationSchema
      .optional()
      .describe(
        "Optional distinct public venue of a linked on-site assignment.",
      ),
    training_components: portableTrainingComponents.optional(),
    topics: taxonomy,
    audience: z.enum(["marketplace", "company"]),
    terms: z.string().max(12000).optional(),
    requires_contract: z.boolean().optional(),
    claim_deadline: instant.nullable().optional(),
    publication: z
      .enum(["draft", "published", "recorded"])
      .optional()
      .describe(
        "Source or requested state. The import review still explicitly authorizes publication.",
      ),
    assignee: portableAssignee
      .extend({
        account_id: z
          .uuid()
          .optional()
          .describe(
            "Destination lecturer account ID for a reviewed direct assignment.",
          ),
      })
      .nullable()
      .optional()
      .describe(
        "Optional lecturer. Portable files can specify just the exact display name. A reviewed direct assignment can also identify the destination account.",
      ),
    internal_customer_price: positiveMoney
      .max(1000000)
      .optional()
      .describe(
        "Full internal assignment value in EUR. The platform retains 100% and the lecturer receives zero. Requires an assigned company course and finance permissions.",
      ),
    pricing: z
      .strictObject({
        basis: z.enum(["gross", "net"]),
        amount: positiveMoney,
        total_amount: positiveMoney
          .optional()
          .describe(
            "Required for fixed_total and must equal amount. For a day, hour or teaching-unit rate, omit it to calculate the total from the schedule. Use at most six fractional timestamp digits for calculated totals. Exports include the recorded total.",
          ),
        currency: z.enum(currencyCodes),
        rate_unit: courseOfferRateUnitSchema,
        platform_percent: z
          .number()
          .min(0)
          .max(100)
          .multipleOf(0.01)
          .optional(),
        platform_share_fixed_total: z
          .number()
          .min(0)
          .max(9999999999.99)
          .multipleOf(0.01)
          .optional(),
        platform_share_per_teaching_day: z
          .number()
          .min(0)
          .max(9999999999.99)
          .multipleOf(0.01)
          .optional()
          .describe(
            "Exact platform fee per distinct local teaching day in the original currency.",
          ),
      })
      .nullable()
      .optional(),
  })
  .superRefine((entry, context) => {
    if (
      entry.internal_customer_price !== undefined &&
      (entry.audience !== "company" ||
        !entry.assignee ||
        (entry.publication !== "recorded" && entry.publication !== "published"))
    )
      context.addIssue({
        code: "custom",
        path: ["internal_customer_price"],
        message:
          "Internal prices require a published or recorded company assignment with a named lecturer.",
      });
    const pricing = entry.pricing;
    if (pricing) {
      const shares = [
        pricing.platform_percent,
        pricing.platform_share_per_teaching_day,
        pricing.platform_share_fixed_total,
      ].filter((share) => share !== undefined);
      if (shares.length > 1 || (shares.length && pricing.basis !== "gross"))
        context.addIssue({
          code: "custom",
          path: ["pricing"],
          message: "Gross pricing can specify one platform share.",
        });
    }
    if (entry.training_components && entry.pricing?.basis !== "gross")
      context.addIssue({
        code: "custom",
        path: ["training_components"],
        message:
          "Training compensation components require gross offer pricing.",
      });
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
type CourseJsonOfferSchedule = {
  run?: z.infer<typeof run> | null;
  offer?: z.infer<typeof offer> | null;
};

const courseJsonPriceIssueText = {
  invalidPriceQuantity:
    "Provide a positive scheduled quantity and match each unpaid break to one exact session. Use at most six fractional digits in timestamps.",
  invalidPriceTotal:
    "The calculated total must be between 0.01 and 9999999999.99 in the selected currency.",
} as const;

type CourseJsonPriceIssue = keyof typeof courseJsonPriceIssueText;
type CourseJsonOfferTotal =
  | {
      total: number;
      currency: (typeof currencyCodes)[number];
      derived: boolean;
    }
  | { issue: CourseJsonPriceIssue }
  | undefined;

/** Preview the same scheduled total the native importer derives. Keep authored amounts for replay and export. */
export function courseJsonOfferTotal({
  offer,
  run,
}: CourseJsonOfferSchedule): CourseJsonOfferTotal {
  const pricing = offer?.pricing;
  if (!pricing) return undefined;
  const { amount, currency, rate_unit, total_amount } = pricing;
  if (total_amount !== undefined)
    return { total: total_amount, currency, derived: false };
  if (!run || rate_unit === "fixed_total")
    return { issue: "invalidPriceQuantity" };
  const training = offer?.training_components;
  const hasSubMicroseconds = ({
    starts_at,
    ends_at,
  }: z.infer<typeof portableSession>) =>
    /\.\d{7}/.test(starts_at) || /\.\d{7}/.test(ends_at);
  if (
    run.sessions.some(hasSubMicroseconds) ||
    training?.unpaid_breaks.some(hasSubMicroseconds)
  )
    return { issue: "invalidPriceQuantity" };
  const unitMinutes =
    training?.configuration.unit_minutes ?? templateTeachingUnitMinutes;
  const quote = scheduledRateQuote(
    amount,
    rate_unit,
    run.sessions,
    run.time_zone,
    unitMinutes,
    training?.unpaid_breaks,
  );
  if (!quote) return { issue: "invalidPriceQuantity" };
  if (!positiveMoney.safeParse(quote.total).success)
    return { issue: "invalidPriceTotal" };
  return { total: quote.total, currency, derived: true };
}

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
  if (
    input.offer?.publication === "recorded" &&
    (!input.offer.linked_course ||
      input.offer.audience !== "company" ||
      !input.offer.assignee ||
      !input.offer.terms?.trim() ||
      input.offer.pricing != null ||
      input.offer.claim_deadline !== undefined ||
      input.offer.requires_contract !== undefined ||
      input.offer.training_components !== undefined ||
      input.offer.location !== undefined)
  )
    context.addIssue({
      code: "custom",
      path: ["offer"],
      message:
        "Recorded assignments require a named internal lecturer and terms, without lecturer billing or publication settings.",
    });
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
  if (
    input.offer?.location !== undefined &&
    (!input.offer.linked_course || input.run?.delivery_type !== "onsite")
  )
    context.addIssue({
      code: "custom",
      path: ["offer", "location"],
      message:
        "An independent assignment venue requires a linked on-site course.",
    });
  if (
    input.run &&
    input.offer?.pricing &&
    input.offer.pricing.rate_unit !== "fixed_total" &&
    input.offer.pricing.total_amount === undefined
  ) {
    const computed = courseJsonOfferTotal(input);
    if (computed && "issue" in computed) {
      context.addIssue({
        code: "custom",
        path: ["offer", "pricing", "total_amount"],
        message: courseJsonPriceIssueText[computed.issue],
        params: { courseJsonPriceIssue: computed.issue },
      });
    }
  }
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

/** Embedded PDF attachments are skipped during JSON course import in general. */
export function isCourseJsonPdfMaterial(
  material: Pick<CourseJsonMaterial, "mime_type" | "name">,
) {
  return (
    material.mime_type === "application/pdf" ||
    /\.pdf$/i.test(material.name.trim())
  );
}

/** Destination ownership is required for offers, configured venues and course material. */
export function courseJsonRequiresCompany({
  offer,
  run,
  materials,
}: CourseJsonPackage) {
  return Boolean(
    offer ||
    run?.delivery?.defaults.venue_name ||
    run?.delivery?.overrides?.some(({ config }) => config.venue_name) ||
    materials?.some(
      (material) =>
        !isCourseJsonPdfMaterial(material) &&
        !isCourseJsonJobFile(material.audience),
    ),
  );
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
        if: {
          required: ["offer"],
          properties: {
            offer: { type: "object", required: ["internal_customer_price"] },
          },
        },
        then: {
          properties: {
            offer: {
              required: ["assignee", "publication"],
              properties: {
                assignee: { type: "object" },
                publication: { enum: ["published", "recorded"] },
                audience: { const: "company" },
                linked_course: { const: true },
                pricing: { type: "null" },
              },
            },
          },
        },
      },
      {
        properties: {
          offer: {
            properties: {
              pricing: {
                if: {
                  type: "object",
                  anyOf: [
                    { required: ["platform_percent"] },
                    { required: ["platform_share_per_teaching_day"] },
                    { required: ["platform_share_fixed_total"] },
                  ],
                },
                then: {
                  properties: { basis: { const: "gross" } },
                  not: {
                    anyOf: [
                      {
                        required: [
                          "platform_percent",
                          "platform_share_per_teaching_day",
                        ],
                      },
                      {
                        required: [
                          "platform_percent",
                          "platform_share_fixed_total",
                        ],
                      },
                      {
                        required: [
                          "platform_share_per_teaching_day",
                          "platform_share_fixed_total",
                        ],
                      },
                    ],
                  },
                },
              },
            },
          },
        },
      },
      {
        properties: {
          offer: {
            properties: {
              pricing: {
                if: {
                  type: "object",
                  properties: { rate_unit: { const: "fixed_total" } },
                },
                then: { required: ["total_amount"] },
              },
            },
          },
        },
      },
      {
        if: { required: ["offer"], properties: { offer: { type: "object" } } },
        then: { required: ["run"], properties: { run: { type: "object" } } },
      },
      {
        if: {
          required: ["offer"],
          properties: { offer: { type: "object", required: ["location"] } },
        },
        then: {
          properties: {
            offer: { properties: { linked_course: { const: true } } },
            run: { properties: { delivery_type: { const: "onsite" } } },
          },
        },
      },
      {
        if: {
          required: ["offer"],
          properties: {
            offer: { type: "object", required: ["training_components"] },
          },
        },
        then: {
          properties: {
            offer: {
              required: ["pricing"],
              properties: {
                pricing: {
                  type: "object",
                  properties: { basis: { const: "gross" } },
                },
              },
            },
          },
        },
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
    offer: offer
      .safeExtend({ assignee: portableAssignee.nullable().optional() })
      .nullable()
      .optional()
      .describe(
        "Portable job details with the assigned lecturer's display name.",
      ),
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
  .superRefine((input, context) => {
    checkPortableLinks(input, context);
    if (input.offer?.pricing && input.offer.pricing.total_amount === undefined)
      context.addIssue({
        code: "custom",
        path: ["offer", "pricing", "total_amount"],
        message: "A priced export includes its recorded total.",
      });
  });

export const companyCourseJsonImportPayloadSchema = z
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

// An operator selects this local target after preview. Portable files must
// never be allowed to choose which existing assignment gets updated.
export const courseJsonImportPayloadSchema =
  companyCourseJsonImportPayloadSchema.safeExtend({
    offer: offer
      .safeExtend({
        existing_job_id: id
          .optional()
          .describe(
            "Explicitly reviewed internal job in the selected company. Requires internal_customer_price and assignment confirmation.",
          ),
      })
      .nullable()
      .optional(),
  });

export const courseJsonImportReceiptSchema = z.strictObject({
  template_id: id.nullable(),
  course_run_id: id.nullable(),
  job_id: id.nullable(),
  published: z.boolean(),
});
export const companyCourseJsonImportReceiptSchema =
  courseJsonImportReceiptSchema.extend({
    client_request_id: id.nullable(),
  });

export type CourseJsonPackage = z.infer<typeof courseJsonPackageSchema>;

/** Portable files deliberately exclude meeting links. Drafts retain the
 * platform and schedule until staff add the private link on the run. */
export function courseJsonNeedsMeeting(run: CourseJsonPackage["run"]) {
  const plan = run?.delivery;
  if (!run || !plan) return false;
  const mode = plan.defaults.mode ?? run.delivery_type;
  const online = (value: string) => value === "online" || value === "hybrid";
  if (!plan.overrides_enabled) return online(mode);
  const changes = plan.overrides ?? [];
  return (
    (changes.length < run.sessions.length && online(mode)) ||
    changes.some(({ config }) => online(config.mode ?? mode))
  );
}

export function courseJsonPublicationIssue({ run, offer }: CourseJsonPackage) {
  if (!offer) return undefined;
  if (
    offer.linked_course &&
    !offer.internal_customer_price &&
    courseJsonNeedsMeeting(run)
  ) {
    return "publishNeedsMeeting" as const;
  }
  if (
    offer.audience !== "company" &&
    (!offer.pricing || !offer.terms?.trim())
  ) {
    return "publishNeedsPrice" as const;
  }
  return undefined;
}

export type CourseJsonMaterial = z.infer<typeof packageMaterial>;
export type CourseJsonImportReceipt = z.infer<
  typeof courseJsonImportReceiptSchema
>;

/** Company uploads use local drafts or customer review requests, with no private staging or direct staffing. */
export function companyCourseJsonRejection({
  course,
  run,
  offer,
  materials,
}: CourseJsonPackage) {
  const importableMaterials = (materials ?? []).filter(
    (material) => !isCourseJsonPdfMaterial(material),
  );
  if (importableMaterials.length || run?.delivery !== undefined)
    return "companyPrivateOptions";
  if (!offer) return;
  if (
    offer.linked_course ||
    offer.audience !== "marketplace" ||
    offer.pricing?.basis !== "gross" ||
    offer.pricing.platform_percent !== undefined ||
    offer.pricing.platform_share_per_teaching_day !== undefined ||
    offer.pricing.platform_share_fixed_total !== undefined ||
    offer.assignee ||
    offer.training_components
  )
    return "companyOfferOptions";
  if (
    course.syllabus !== undefined ||
    course.prerequisites !== undefined ||
    course.exam_required !== undefined ||
    course.planning_budget !== undefined ||
    run?.teaching_language !== undefined ||
    run?.exam_required !== undefined
  )
    return "companyOfferCourseOptions";
}

type CourseJsonValidationIssue = {
  path: string;
  message: string;
  code?: string;
  pricingIssue?: CourseJsonPriceIssue;
};

/** Report the location of invalid entries without copying user-authored values into errors. */
export class CourseJsonValidationError extends Error {
  readonly issues: CourseJsonValidationIssue[];

  constructor(
    issues: CourseJsonValidationIssue[],
    readonly syntax?: SyntaxError,
  ) {
    super("invalid_course_json");
    this.issues = issues;
  }
}

function parseCourseJson(value: unknown): CourseJsonPackage {
  const result = courseJsonPackageSchema.safeParse(value);
  if (result.success) return result.data;
  throw new CourseJsonValidationError(
    result.error.issues.map((issue) => {
      const pricingIssue =
        issue.code === "custom"
          ? issue.params?.courseJsonPriceIssue
          : undefined;
      return {
        path: issue.path.map(String).join(".") || "$",
        code: issue.code,
        message:
          issue.code === "unrecognized_keys"
            ? "Unexpected field."
            : issue.message,
        ...(pricingIssue === "invalidPriceQuantity" ||
        pricingIssue === "invalidPriceTotal"
          ? { pricingIssue }
          : {}),
      };
    }),
  );
}

type VerifiedMaterialBytes = {
  bytes: Uint8Array<ArrayBuffer>;
  content_base64: string;
  size_bytes: number;
  sha256: string;
};

const verifiedMaterialCache = new WeakMap<
  CourseJsonMaterial,
  VerifiedMaterialBytes
>();

/** Retrieve previously decoded and SHA-256-verified bytes only when material fields are unchanged. */
export function getVerifiedCourseJsonBytes(
  material: CourseJsonMaterial,
): Uint8Array<ArrayBuffer> | undefined {
  const cached = verifiedMaterialCache.get(material);
  if (
    !cached ||
    cached.content_base64 !== material.content_base64 ||
    cached.size_bytes !== material.size_bytes ||
    cached.sha256 !== material.sha256
  )
    return undefined;
  return cached.bytes;
}

/** Record decoded bytes that have already passed size_bytes and SHA-256 verification. */
export function cacheVerifiedCourseJsonBytes(
  material: CourseJsonMaterial,
  bytes: Uint8Array<ArrayBuffer>,
) {
  verifiedMaterialCache.set(material, {
    bytes,
    content_base64: material.content_base64,
    size_bytes: material.size_bytes,
    sha256: material.sha256,
  });
}

/** Preserve verified material byte caches across cloning or schema re-parsing. */
export function copyVerifiedCourseJsonMaterialCache(
  source: readonly CourseJsonMaterial[] | undefined,
  target: readonly CourseJsonMaterial[] | undefined,
) {
  if (!source || !target) return;
  const count = Math.min(source.length, target.length);
  for (let i = 0; i < count; i++) {
    const src = source[i];
    const dst = target[i];
    if (!src || !dst) continue;
    const bytes = getVerifiedCourseJsonBytes(src);
    if (
      bytes &&
      src.content_base64 === dst.content_base64 &&
      src.size_bytes === dst.size_bytes &&
      src.sha256 === dst.sha256
    ) {
      cacheVerifiedCourseJsonBytes(dst, bytes);
    }
  }
}

/** Convert the bounded embedded base64 into bytes without passing a data URL to a renderer. */
export function decodeCourseJsonBytes(material: CourseJsonMaterial) {
  const cached = getVerifiedCourseJsonBytes(material);
  if (cached) return cached.slice();
  const buffer = atob(material.content_base64);
  if (buffer.length !== material.size_bytes)
    throw new CourseJsonValidationError([
      {
        path: "materials",
        code: "file_size",
        message: "The decoded file size differs from size_bytes.",
      },
    ]);
  const bytes = new Uint8Array(buffer.length);
  for (let i = 0; i < buffer.length; i++) bytes[i] = buffer.charCodeAt(i);
  return bytes;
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

/** Parse course JSON before checking the schema and any embedded file hashes. */
function decodeCourseJson(text: string): unknown {
  try {
    return JSON.parse(text);
  } catch (error) {
    throw new CourseJsonValidationError(
      [
        {
          path: "$",
          code: "syntax",
          message: "The file must contain valid JSON.",
        },
      ],
      error instanceof SyntaxError ? error : undefined,
    );
  }
}

/** Validate an individual JSON file selected in the picker. */
export async function readCourseJsonPackage(file: File) {
  if (file.size === 0 || file.size > maximumCourseJsonPackageBytes)
    throw new CourseJsonValidationError([
      {
        path: "$",
        code: "size",
        message: "Expected a JSON file of up to 34 MiB.",
      },
    ]);
  const text = await file.text().catch(() => "");
  return verifyCourseJsonPackage(decodeCourseJson(text));
}

/** Only native packages in a ZIP proceed to validation. Archives can carry schema and planning reports. */
export async function readArchivedCourseJsonPackage(bytes: Uint8Array) {
  const value = decodeCourseJson(new TextDecoder().decode(bytes));
  if (
    typeof value !== "object" ||
    value === null ||
    !("format" in value) ||
    value.format !== "luminovia.course"
  )
    return null;
  return verifyCourseJsonPackage(value);
}

/** Verify all file lengths and hashes before the upload or creation workflows can start. */
async function verifyCourseJsonPackage(value: unknown) {
  const parsed = parseCourseJson(value);
  for (const [index, material] of (parsed.materials ?? []).entries()) {
    if (isCourseJsonPdfMaterial(material)) continue;
    const bytes = decodeCourseJsonBytes(material);
    if ((await courseJsonSha256(bytes)) !== material.sha256)
      throw new CourseJsonValidationError([
        {
          path: `materials.${index}.sha256`,
          code: "digest",
          message: "The SHA-256 hash does not match the embedded bytes.",
        },
      ]);
    cacheVerifiedCourseJsonBytes(material, bytes);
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

export const courseJsonExampleKinds = [
  "course",
  "template",
  "marketplace",
  "offer",
  "priced",
  "company",
] as const;
export type CourseJsonExampleKind = (typeof courseJsonExampleKinds)[number];

/** Stable filenames are shared by Portal downloads and checked-in examples. */
export const courseJsonExampleFilenames: Record<CourseJsonExampleKind, string> =
  {
    course: "luminovia-kurs-beispiel.json",
    template: "luminovia-kursvorlage-beispiel.json",
    marketplace: "luminovia-stellenanzeige-beispiel.json",
    offer: "luminovia-auftrag-beispiel.json",
    priced: "luminovia-auftrag-verguetung-beispiel.json",
    company: "luminovia-unternehmensauftrag-beispiel.json",
  };

const exampleOffer: NonNullable<CourseJsonPackage["offer"]> = {
  linked_course: true,
  title: exampleCourse.course.title,
  description: exampleCourse.course.description,
  audience: "marketplace",
  terms: "Vorbereitung und Durchführung aller aufgeführten Termine.",
  requires_contract: true,
  claim_deadline: "2027-10-18T18:00:00+02:00",
  publication: "published",
  pricing: {
    basis: "gross",
    amount: 1200,
    total_amount: 1200,
    currency: "EUR",
    rate_unit: "fixed_total",
    platform_percent: 50,
  },
};

/** Use the same portable envelope for downloads and regression fixtures. */
export function courseJsonExample(
  kind: CourseJsonExampleKind,
): CourseJsonPackage {
  switch (kind) {
    case "template":
      return { ...exampleCourse, run: null, materials: [] };
    case "marketplace":
      return {
        ...exampleCourse,
        course: {
          title: exampleCourse.course.title,
          description: exampleCourse.course.description,
        },
        run: {
          time_zone: exampleCourse.run!.time_zone,
          delivery_type: exampleCourse.run!.delivery_type,
          sessions: exampleCourse.run!.sessions,
        },
        offer: { ...exampleOffer, linked_course: false },
        materials: [],
      };
    case "offer":
      return {
        ...exampleCourse,
        offer: { ...exampleOffer, assignee: { display_name: "Alex Beispiel" } },
      };
    case "priced": {
      const draft = exampleCourse.run!;
      const firstSession = draft.sessions[0];
      if (!firstSession) throw new Error("course_json_example_session");
      return {
        ...exampleCourse,
        run: { ...draft, delivery_type: "onsite", venue: "Schulungszentrum" },
        offer: {
          ...exampleOffer,
          location: "Schulungszentrum, Raum B",
          publication: "draft",
          training_components: {
            configuration: {
              unit_minutes: 45,
              components: [
                {
                  kind: "on_site",
                  basis: "physical_session",
                  treatment: "pass_through",
                  label: "Vor-Ort-Pauschale",
                  customer_rate: "25.00",
                  reason: "Zusätzliche Anfahrt am ersten Unterrichtstag.",
                  session_rates: [{ ...firstSession, rate: "32.50" }],
                },
              ],
            },
            unpaid_breaks: [{ ...firstSession, minutes: 15 }],
            physical_sessions: draft.sessions,
          },
        },
        materials: [],
      };
    }
    case "company":
      return {
        ...exampleCourse,
        offer: {
          linked_course: true,
          title: exampleCourse.course.title,
          audience: "company",
          terms: "Interne Durchführung für das ausgewählte Unternehmen.",
          publication: "draft",
        },
      };
    case "course":
      return { ...exampleCourse };
  }
}
