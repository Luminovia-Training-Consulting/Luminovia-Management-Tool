/** Platform plans are ordered commands against the portal's reviewed resource types. */
import { z } from "zod";

export const planKey = z.string().regex(/^[A-Za-z][A-Za-z0-9_-]{0,63}$/);
export const planActionSchema = z.enum([
  "read",
  "create",
  "update",
  "archive",
  "delete",
]);
export type PlatformAction = z.infer<typeof planActionSchema>;

export const platformPlanOperation = z.strictObject({
  key: planKey,
  kind: z.string().regex(/^[a-z][a-z0-9_]{0,79}$/),
  action: planActionSchema,
  id: z.uuid().optional(),
  revision: z.string().min(1).max(128).optional(),
  values: z.record(z.string(), z.json()).optional(),
});

export const platformPlanSchema = z
  .strictObject({
    format: z.literal("luminovia.platform.plan"),
    version: z.literal(1),
    operations: z.array(platformPlanOperation).min(1).max(25),
  })
  .superRefine(({ operations }, context) => {
    const keys = new Set<string>();
    for (const [index, command] of operations.entries()) {
      if (keys.has(command.key))
        context.addIssue({
          code: "custom",
          path: ["operations", index, "key"],
          message: "Duplicate operation key.",
        });
      keys.add(command.key);
      if (command.action === "create" && (command.id || command.revision))
        context.addIssue({
          code: "custom",
          path: ["operations", index],
          message: "Creation generates a new ID.",
        });
      if (command.action === "read" && command.revision)
        context.addIssue({
          code: "custom",
          path: ["operations", index, "revision"],
          message: "Read the current revision without supplying a version.",
        });
      if (
        command.action === "delete" &&
        (operations.length !== 1 || !command.id)
      )
        context.addIssue({
          code: "custom",
          path: ["operations", index],
          message: "A permanent deletion has one target and its own plan.",
        });
      if (
        (command.action === "update" || command.action === "archive") &&
        !command.revision
      )
        context.addIssue({
          code: "custom",
          path: ["operations", index, "revision"],
          message: "An update requires the current revision.",
        });
    }
  });
export type PlatformPlan = z.infer<typeof platformPlanSchema>;
export type PlatformOperation = z.infer<typeof platformPlanOperation>;

export const platformResultEntrySchema = z.strictObject({
  key: planKey,
  kind: z.string(),
  action: planActionSchema,
  id: z.uuid().optional(),
  revision: z.string().optional(),
  values: z.record(z.string(), z.json()).optional(),
  editable: z.array(z.string()).optional(),
});

export const platformPlanResultSchema = z.strictObject({
  format: z.literal("luminovia.platform.result"),
  version: z.literal(1),
  applied: z.boolean(),
  results: z.array(platformResultEntrySchema).max(25),
});
export type PlatformPlanResult = z.infer<typeof platformPlanResultSchema>;
export type PlatformPlanResultEntry = z.infer<typeof platformResultEntrySchema>;

/** A bounded title projection for selecting already authorised records. */
export const platformTargetsSchema = z.strictObject({
  items: z.array(z.strictObject({ id: z.uuid(), label: z.string() })).max(50),
  next_cursor: z.uuid().nullable(),
});

/** Also describe constraints that cannot be inferred from the JSON properties alone. */
export function platformDocumentSchema(
  resources: readonly {
    kind: string;
    actions: readonly PlatformAction[];
  }[] = [],
) {
  const actionIs = (...actions: PlatformAction[]) => ({
    required: ["action"],
    properties: { action: { enum: actions } },
  });
  return {
    ...z.toJSONSchema(platformPlanSchema),
    title: "Luminovia platform plan v1",
    description:
      "Operations run in order. Use the same portal's current revision for changes. Preview first. An exact apply retry uses the same request ID. A single permanent delete additionally requires the native preview revision and confirmation DELETE.",
    allOf: [
      {
        properties: {
          operations: {
            items: {
              ...(resources.length
                ? {
                    oneOf: resources.map(({ kind, actions }) => ({
                      properties: {
                        kind: { const: kind },
                        action: { enum: actions },
                      },
                      required: ["kind", "action"],
                    })),
                  }
                : {}),
              allOf: [
                {
                  if: actionIs("create"),
                  then: {
                    not: {
                      anyOf: [{ required: ["id"] }, { required: ["revision"] }],
                    },
                  },
                },
                {
                  if: actionIs("read"),
                  then: { not: { required: ["revision"] } },
                },
                {
                  if: actionIs("update", "archive"),
                  then: { required: ["revision"] },
                },
                { if: actionIs("delete"), then: { required: ["id"] } },
              ],
            },
          },
        },
      },
      {
        if: { properties: { operations: { contains: actionIs("delete") } } },
        then: { properties: { operations: { maxItems: 1 } } },
      },
    ],
    $defs: {
      reference: z.toJSONSchema(z.strictObject({ $ref: planKey }), {
        target: "draft-2020-12",
      }),
    },
  };
}
