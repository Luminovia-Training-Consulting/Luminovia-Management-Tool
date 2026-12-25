import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import type { SaveInternalCoursePricesInput } from '../../shared/generated/rust'
import { coursePageSize, courseRequest, type CourseCursor } from './course-library'
import { getDateTimeFormatter } from './format-cache'
import { sessionRequest } from './order-request'
import { abortSignalAny, abortSignalTimeout } from './abort-signal'

export type PricePeriod = {
  id: string
  from: string
  to: string
  amount: string
}

export type ParsedPricePeriod = {
  from: string
  to: string
  amount: number
}

/**
 * Exact wire item accepted by `save_internal_course_prices`: omits optional
 * `calculation`, `fee`, and `expected_fee` keys because the backend rejects
 * explicit `null` values for those fields.
 */
export type InternalCoursePriceWrite = {
  job_id: string
  amount: number
  expected: number | null
}

export type InternalCourseItem = {
  jobId: string
  title: string
  firstSessionAt: string | null
  existingAmount: number | null
  currency: string
}

export type PeriodMatchSummary = {
  changes: InternalCoursePriceWrite[]
  matchedCourses: Array<{ item: InternalCourseItem; amount: number }>
  protectedCount: number
  unmatchedCount: number
}

const isoDateSchema = z.string().regex(/^\d{4}-\d{2}-\d{2}$/)
const positiveAmountSchema = z.number().finite().positive().max(1_000_000)

const rawPeriodSchema = z
  .object({
    from: z.string().optional(),
    von: z.string().optional(),
    to: z.string().optional(),
    bis: z.string().optional(),
    amount: z.union([z.number(), z.string()]).optional(),
    kundenpreis: z.union([z.number(), z.string()]).optional(),
    preis: z.union([z.number(), z.string()]).optional(),
  })
  .strict()

function parseDecimal(value: number | string | undefined): number | null {
  if (typeof value === 'number') return Number.isFinite(value) && value > 0 ? value : null
  if (typeof value !== 'string') return null
  const normalized = value.trim().replace(/\s/g, '').replace(',', '.')
  if (!/^\d+(?:\.\d{1,2})?$/.test(normalized)) return null
  const parsed = Number(normalized)
  return Number.isFinite(parsed) && parsed > 0 ? parsed : null
}

function roundCurrency(value: number): number {
  return Math.round(value * 100) / 100
}

function localIsoDay(timestamp: string): string {
  const date = new Date(timestamp)
  if (Number.isNaN(date.getTime())) return ''
  const parts = getDateTimeFormatter('en-CA', {
    timeZone: 'Europe/Berlin',
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  }).formatToParts(date)
  const year = parts.find((p) => p.type === 'year')?.value ?? ''
  const month = parts.find((p) => p.type === 'month')?.value ?? ''
  const day = parts.find((p) => p.type === 'day')?.value ?? ''
  return year && month && day ? `${year}-${month}-${day}` : ''
}

export function parsePeriodsInput(rows: readonly PricePeriod[]): {
  periods: ParsedPricePeriod[]
  error?: string
} {
  const periods: ParsedPricePeriod[] = []
  for (let idx = 0; idx < rows.length; idx++) {
    const row = rows[idx]!
    if (!row.from.trim() && !row.to.trim() && !row.amount.trim()) continue
    const fromParsed = isoDateSchema.safeParse(row.from.trim())
    const toParsed = isoDateSchema.safeParse(row.to.trim())
    const amountParsed = parseDecimal(row.amount)
    if (!fromParsed.success || !toParsed.success || fromParsed.data > toParsed.data) {
      return { periods: [], error: `Zeitraum ${idx + 1}: Bitte gültiges Von-/Bis-Datum prüfen.` }
    }
    if (amountParsed === null || !positiveAmountSchema.safeParse(amountParsed).success) {
      return { periods: [], error: `Zeitraum ${idx + 1}: Bitte positiven Kundenpreis eingeben.` }
    }
    periods.push({
      from: fromParsed.data,
      to: toParsed.data,
      amount: roundCurrency(amountParsed),
    })
  }
  return { periods }
}

export function parsePeriodsJson(raw: string): {
  periods: ParsedPricePeriod[]
  error?: string
} {
  const trimmed = raw.trim()
  if (!trimmed) return { periods: [], error: 'Bitte ein JSON-Array mit Zeiträumen einfügen.' }
  let parsed: unknown
  try {
    parsed = JSON.parse(trimmed)
  } catch {
    return { periods: [], error: 'Ungültiges JSON-Format. Erwartet wird ein Array von Zeiträumen.' }
  }
  const items = Array.isArray(parsed)
    ? parsed
    : parsed &&
        typeof parsed === 'object' &&
        'periods' in parsed &&
        Array.isArray((parsed as { periods?: unknown }).periods)
      ? (parsed as { periods: unknown[] }).periods
      : null
  if (!items || !items.length) {
    return { periods: [], error: 'Das JSON muss mindestens einen Zeitraum enthalten.' }
  }
  const periods: ParsedPricePeriod[] = []
  for (let idx = 0; idx < items.length; idx++) {
    const entry = rawPeriodSchema.safeParse(items[idx])
    if (!entry.success) {
      return {
        periods: [],
        error: `Eintrag ${idx + 1} hat unbekannte oder ungültige Felder (erlaubt: from/von, to/bis, amount/kundenpreis).`,
      }
    }
    const from = (entry.data.from ?? entry.data.von ?? '').trim()
    const to = (entry.data.to ?? entry.data.bis ?? '').trim()
    const amount = parseDecimal(entry.data.amount ?? entry.data.kundenpreis ?? entry.data.preis)
    if (!isoDateSchema.safeParse(from).success || !isoDateSchema.safeParse(to).success || from > to) {
      return { periods: [], error: `Eintrag ${idx + 1}: Ungültiges Von-/Bis-Datum (YYYY-MM-DD).` }
    }
    if (amount === null || !positiveAmountSchema.safeParse(amount).success) {
      return { periods: [], error: `Eintrag ${idx + 1}: Kundenpreis muss größer als 0 sein.` }
    }
    periods.push({ from, to, amount: roundCurrency(amount) })
  }
  return { periods }
}

/**
 * Matches confirmed internal courses to period price rules by their earliest session date.
 * Existing differing prices remain protected and are counted instead of overwritten.
 */
export function matchInternalCourses(
  courses: readonly InternalCourseItem[],
  periods: readonly ParsedPricePeriod[],
): PeriodMatchSummary {
  const changes: InternalCoursePriceWrite[] = []
  const matchedCourses: Array<{ item: InternalCourseItem; amount: number }> = []
  let protectedCount = 0
  let unmatchedCount = 0

  for (const item of courses) {
    if (!item.firstSessionAt) {
      unmatchedCount++
      continue
    }
    const day = localIsoDay(item.firstSessionAt)
    const period = periods.find((entry) => day >= entry.from && day <= entry.to)
    if (!period) {
      unmatchedCount++
      continue
    }
    if (item.existingAmount !== null && Math.abs(item.existingAmount - period.amount) > 0.001) {
      protectedCount++
      continue
    }
    if (item.existingAmount !== null && Math.abs(item.existingAmount - period.amount) <= 0.001) {
      continue
    }
    if (changes.length >= 120) break
    changes.push({
      job_id: item.jobId,
      amount: period.amount,
      expected: item.existingAmount,
    })
    matchedCourses.push({ item, amount: period.amount })
  }

  return { changes, matchedCourses, protectedCount, unmatchedCount }
}

const internalRunsSchema = z.array(
  z.object({
    id: z.string(),
    created_at: z.string(),
    jobs: z.array(
      z.object({
        id: z.string(),
        title: z.string(),
        company_internal: z.boolean(),
        first_session: z.array(z.object({ starts_at: z.string() })).optional(),
      }),
    ),
  }),
)

const internalPriceSchema = z
  .object({
    amount: z.union([z.number(), z.string()]).nullable(),
    currency: z.string(),
  })
  .nullable()

export type InternalCoursePage = {
  items: InternalCourseItem[]
  nextCursor: CourseCursor | null
  hasMore: boolean
}

export async function loadInternalCourses(
  client: SupabaseClient,
  session: Session,
  signal: AbortSignal,
  own = false,
  cursor?: CourseCursor,
): Promise<InternalCoursePage> {
  const requestSignal = abortSignalAny([signal, abortSignalTimeout(15_000)])
  const request = {
    ...courseRequest(session.user.id, cursor, false),
    metadata: false,
    own,
    internal: true,
  }
  const raw = await sessionRequest(client, session, 'course_library', request, requestSignal)
  const runs = internalRunsSchema.parse(raw)
  const lastRun = runs.at(-1)
  const hasMore = runs.length === coursePageSize && Boolean(lastRun)
  const nextCursor: CourseCursor | null =
    hasMore && lastRun ? { id: lastRun.id, created_at: lastRun.created_at } : null
  const jobs: Array<{ jobId: string; title: string; firstSessionAt: string | null }> = []
  const seen = new Set<string>()
  for (const run of runs) {
    for (const job of run.jobs) {
      if (!job.company_internal || seen.has(job.id)) continue
      seen.add(job.id)
      jobs.push({
        jobId: job.id,
        title: job.title,
        firstSessionAt: job.first_session?.[0]?.starts_at ?? null,
      })
    }
  }
  const items: InternalCourseItem[] = []
  for (let offset = 0; offset < jobs.length; offset += 8) {
    const chunk = jobs.slice(offset, offset + 8)
    const prices = await Promise.all(
      chunk.map(async (job) => {
        const res = await sessionRequest(
          client,
          session,
          'internal_course_price',
          { p_job_id: job.jobId },
          requestSignal,
        )
        const parsed = internalPriceSchema.parse(res)
        const amount =
          parsed?.amount === null || parsed?.amount === undefined ? null : parseDecimal(parsed.amount)
        return {
          ...job,
          existingAmount: amount,
          currency: parsed?.currency ?? 'EUR',
        }
      }),
    )
    items.push(...prices)
  }
  return { items, nextCursor, hasMore }
}

export async function saveInternalCoursePrices(
  client: SupabaseClient,
  session: Session,
  changes: InternalCoursePriceWrite[],
  signal: AbortSignal,
) {
  const payload: SaveInternalCoursePricesInput = { p_prices: changes }
  return sessionRequest(client, session, 'save_internal_course_prices', payload, signal)
}
