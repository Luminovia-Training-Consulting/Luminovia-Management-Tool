import { forecastSchema } from '../operations/finance-schema'
export { forecastSchema }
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
