/** Responses shared by the operations screens and the native OpenAPI catalogue. */
import { currencyCodes } from '../courses/currencies'
import { z } from 'zod'
import { validZone } from '../courses/dates'

const zone = z.string().refine(validZone)
/** Amounts and their visibility flags are reported for each currency and month. */
export const forecastSchema = z.object({
  from: z.iso.date(),
  until: z.iso.date(),
  time_zone: zone,
  pipeline_probability: z.number().min(0).max(1),
  gross_authorized: z.boolean(),
  payment_basis: z.literal('lecturer_invoice_payment_records'),
  confirmed_course_count: z.number().int().nonnegative().optional(),
  confirmed_assignment_count: z.number().int().nonnegative().optional(),
  months: z.array(
    z.object({
      month: z.iso.date(),
      currency: z.enum(currencyCodes),
      accepted_lecturer_cost: z.number(),
      confirmed_count: z.number().int().nonnegative().optional(),
      internal_count: z.number().int().nonnegative().optional(),
      unpriced_internal_count: z.number().int().nonnegative().nullable().optional(),
      accepted_gross_known: z.number().nullable(),
      accepted_margin_known: z.number().nullable(),
      priced_lecturer_cost: z.number().nullable().optional(),
      unknown_gross_claims: z.number().int().nullable(),
      pipeline_lecturer_cost_known: z.number().nullable(),
      pipeline_cost_unknown_positions: z.number().int().nonnegative().default(0),
      pipeline_gross_known: z.number().nullable(),
      pipeline_margin_known: z.number().nullable().optional(),
      pipeline_margin_unknown_positions: z.number().int().nonnegative().nullable().optional(),
      lecturer_invoice_payments: z.number(),
    }),
  ),
})
import { exactAmount, exactCents } from './exact-money'

/** Subtract only fees paired with known income. A fee-only assignment must
 * remain in the cost column without reducing the margin of priced courses. */
function margin(gross: number | null, paired: number | null) {
  if (gross === null || paired === null) return null
  const income = exactCents(gross)
  const fees = exactCents(paired)
  const difference = income === null || fees === null ? null : exactAmount(income - fees)
  if (difference === null) throw new Error('forecast_amount_out_of_range')
  return difference
}

/** Consume only authorised inputs. The optional full scenario stays server-calculated. */
export function browserForecast(input: unknown) {
  const report = forecastSchema.parse(input)
  return {
    ...report,
    months: report.months.map(({ priced_lecturer_cost, ...row }) => ({
      ...row,
      accepted_gross_known: report.gross_authorized ? row.accepted_gross_known : null,
      accepted_margin_known: !report.gross_authorized
        ? null
        : priced_lecturer_cost === undefined
          ? row.accepted_margin_known
          : margin(row.accepted_gross_known, priced_lecturer_cost),
    })),
  }
}
