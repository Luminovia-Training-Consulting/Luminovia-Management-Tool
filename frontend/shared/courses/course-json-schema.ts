/** Lazy-loaded JSON Schema export for portable course exchange packages. */
import { z } from 'zod'
import { courseJsonPackageSchema } from './course-json-package.ts'

/** Publish the exchange shapes and the conditional fields JSON Schema can express. */
export function courseJsonPortableSchema() {
  return {
    ...z.toJSONSchema(courseJsonPackageSchema),
    title: 'Luminovia course and assignment exchange v1',
    description:
      'A template, scheduled course, or full assignment. Destination lookups, schedule and pricing checks, file hashes and publication are checked by the portal.',
    allOf: [
      {
        if: {
          required: ['offer'],
          properties: {
            offer: { type: 'object', required: ['internal_customer_price'] },
          },
        },
        then: {
          properties: {
            offer: {
              required: ['assignee', 'publication'],
              properties: {
                assignee: { type: 'object' },
                publication: { enum: ['published', 'recorded'] },
                audience: { const: 'company' },
                linked_course: { const: true },
                pricing: { type: 'null' },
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
                  type: 'object',
                  anyOf: [
                    { required: ['platform_percent'] },
                    { required: ['platform_share_per_teaching_day'] },
                    { required: ['platform_share_fixed_total'] },
                  ],
                },
                then: {
                  properties: { basis: { const: 'gross' } },
                  not: {
                    anyOf: [
                      {
                        required: ['platform_percent', 'platform_share_per_teaching_day'],
                      },
                      {
                        required: ['platform_percent', 'platform_share_fixed_total'],
                      },
                      {
                        required: ['platform_share_per_teaching_day', 'platform_share_fixed_total'],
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
                  type: 'object',
                  properties: { rate_unit: { const: 'fixed_total' } },
                },
                then: { required: ['total_amount'] },
              },
            },
          },
        },
      },
      {
        if: { required: ['offer'], properties: { offer: { type: 'object' } } },
        then: { required: ['run'], properties: { run: { type: 'object' } } },
      },
      {
        if: {
          required: ['offer'],
          properties: { offer: { type: 'object', required: ['location'] } },
        },
        then: {
          properties: {
            offer: { properties: { linked_course: { const: true } } },
            run: { properties: { delivery_type: { const: 'onsite' } } },
          },
        },
      },
      {
        if: {
          required: ['offer'],
          properties: {
            offer: { type: 'object', required: ['training_components'] },
          },
        },
        then: {
          properties: {
            offer: {
              required: ['pricing'],
              properties: {
                pricing: {
                  type: 'object',
                  properties: { basis: { const: 'gross' } },
                },
              },
            },
          },
        },
      },
      {
        if: {
          required: ['offer'],
          properties: {
            offer: {
              type: 'object',
              properties: { audience: { const: 'marketplace' } },
            },
          },
        },
        then: {
          properties: {
            offer: {
              required: ['pricing', 'terms'],
              properties: {
                pricing: { type: 'object' },
                terms: { minLength: 1 },
              },
            },
          },
        },
      },
    ],
  }
}
