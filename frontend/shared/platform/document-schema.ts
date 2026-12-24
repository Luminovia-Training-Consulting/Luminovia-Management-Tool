/** Lazy-loaded JSON Schema export for platform transfer plans. */
import { z } from 'zod'
import { planKey, platformPlanSchema, type PlatformAction } from './contracts.ts'

/** Also describe constraints that cannot be inferred from the JSON properties alone. */
export function platformDocumentSchema(
  resources: readonly {
    kind: string
    actions: readonly PlatformAction[]
  }[] = [],
) {
  const actionIs = (...actions: PlatformAction[]) => ({
    required: ['action'],
    properties: { action: { enum: actions } },
  })
  return {
    ...z.toJSONSchema(platformPlanSchema),
    title: 'Luminovia platform plan v1',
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
                      required: ['kind', 'action'],
                    })),
                  }
                : {}),
              allOf: [
                {
                  if: actionIs('create'),
                  then: {
                    not: {
                      anyOf: [{ required: ['id'] }, { required: ['revision'] }],
                    },
                  },
                },
                {
                  if: actionIs('read'),
                  then: { not: { required: ['revision'] } },
                },
                {
                  if: actionIs('update', 'archive'),
                  then: { required: ['revision'] },
                },
                { if: actionIs('delete'), then: { required: ['id'] } },
              ],
            },
          },
        },
      },
      {
        if: { properties: { operations: { contains: actionIs('delete') } } },
        then: { properties: { operations: { maxItems: 1 } } },
      },
    ],
    $defs: {
      reference: z.toJSONSchema(z.strictObject({ $ref: planKey }), {
        target: 'draft-2020-12',
      }),
    },
  }
}
