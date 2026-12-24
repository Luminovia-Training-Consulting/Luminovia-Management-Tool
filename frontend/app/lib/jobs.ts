import { jobFiltersSchema } from '../../shared/jobs/discovery-schema'
import { sessionRequest } from './order-request'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { formatCurrencyDe, getDateTimeFormatter } from './format-cache'
import {
  fetchPortalQuery,
  invalidatePortalQueriesForUser,
  portalDomainKey,
  swrPortalQuery,
} from './query-client'

const id = z.uuid()
const instant = z.iso.datetime({ offset: true })
const count = z.int().nonnegative()
const cursor = z.strictObject({
  id,
  number: z.string().regex(/^-?\d+(?:\.\d+)?$/),
  text: z.string(),
  urgent: z.boolean(),
  fingerprint: z.string().regex(/^[a-f0-9]{32}$/),
})
const job = z.object({
  id,
  title: z.string(),
  description: z.string(),
  customer_name: z.string(),
  customer_hidden: z.boolean().optional(),
  dispatch_only: z.boolean().optional(),
  company_internal: z.boolean().optional(),
  status: z.enum(['draft', 'published', 'filled', 'archived']),
  delivery_type: z.enum(['online', 'onsite']),
  delivery_summary: z.object({ mode: z.enum(['online', 'onsite', 'hybrid', 'mixed']) }).nullish(),
  location: z.string(),
  time_zone: z.string().refine((zone) => {
    try {
      getDateTimeFormatter('de-DE', { timeZone: zone })
      return true
    } catch {
      return false
    }
  }),
  total_amount: z.number().nonnegative().nullable(),
  currency: z.enum(['EUR', 'AUD', 'USD', 'CHF']),
})
const card = job.extend({ first_starts_at: instant.nullable(), session_count: count })
const page = z.object({
  items: z.array(card).max(50),
  has_more: z.boolean(),
  next_cursor: cursor.nullable(),
})
const assignedLecturerRef = z.object({
  id,
  name: z.string().optional(),
  display_name: z.string().optional(),
})
const detail = job.extend({
  terms_version: z.int().positive().optional(),
  amount: z.number().nonnegative().nullish(),
  rate_unit: z.string().nullish(),
  capacity: z.int().positive(),
  open_positions: count,
  confirmed_count: count,
  claim_deadline: instant.nullable(),
  requires_contract: z.boolean(),
  terms: z.string(),
  course_run_id: id.nullish(),
  assigned_lecturers: z.array(assignedLecturerRef).optional(),
  confirmed_lecturers: z.array(assignedLecturerRef).optional(),
  job_sessions: z.array(z.object({ id, job_id: id, starts_at: instant, ends_at: instant })),
})

export type JobCard = z.infer<typeof card>
export type JobDetail = z.infer<typeof detail>
export type JobCursor = z.infer<typeof cursor>
export type JobError = 'denied' | 'unavailable'
export const jobStatus = {
  draft: 'Entwurf',
  published: 'Veröffentlicht',
  filled: 'Besetzt',
  archived: 'Archiviert',
}
const modes = { online: 'Online', onsite: 'Vor Ort', hybrid: 'Hybrid', mixed: 'Gemischt' }

export function jobMode(value: JobCard | JobDetail) {
  return modes[value.delivery_summary?.mode ?? value.delivery_type]
}

export function jobCustomer(value: JobCard | JobDetail) {
  return value.customer_hidden || value.dispatch_only ? '' : value.customer_name
}

export function jobTotal(value: JobCard | JobDetail) {
  if (value.dispatch_only || value.company_internal || value.total_amount === null) return null
  return formatCurrencyDe(value.total_amount, value.currency)
}

export function jobTime(zone: string, start: string, end?: string) {
  const format = getDateTimeFormatter('de-DE', { timeZone: zone, dateStyle: 'medium', timeStyle: 'short' })
  return end ? format.formatRange(new Date(start), new Date(end)) : format.format(new Date(start))
}

export function jobError(error: unknown): JobError {
  return (error instanceof Error && error.message === 'session_changed') ||
    (error &&
      typeof error === 'object' &&
      (('code' in error && ['42501', 'PT403', 'PT401', 'PGRST301'].includes(String(error.code))) ||
        ('status' in error && [401, 403].includes(Number(error.status)))))
    ? 'denied'
    : 'unavailable'
}

// Keep the signed cursor opaque. A repeated page or a mismatched last key
// must not silently duplicate results or offer an endless "load more" action.
export function parseJobs(data: unknown, existing: readonly JobCard[]) {
  const result = page.parse(data)
  const seen = new Set(existing.map((item) => item.id))
  for (const item of result.items) {
    if (seen.has(item.id)) throw new Error('duplicate_job')
    seen.add(item.id)
  }
  if (
    result.has_more !== Boolean(result.next_cursor) ||
    (result.next_cursor && result.next_cursor.id !== result.items.at(-1)?.id)
  )
    throw new Error('invalid_job_cursor')
  return result
}

export function parseJob(data: unknown, selected: string) {
  const result = detail.parse(data)
  if (
    result.id !== selected ||
    new Set(result.job_sessions.map((slot) => slot.id)).size !== result.job_sessions.length ||
    result.job_sessions.some(
      (slot) => slot.job_id !== selected || Date.parse(slot.ends_at) <= Date.parse(slot.starts_at),
    )
  )
    throw new Error('invalid_job_detail')
  return result
}

export function jobId(value: unknown) {
  return id.safeParse(value).data?.toLowerCase()
}

export const defaultJobFilters = {
  customer: '',
  delivery: '',
  status: '',
  currency: '',
  from: '',
  to: '',
  sort: 'soonest',
  available_only: false,
  unit: '',
  zone: 'Europe/Berlin',
  topic_ids: [] as string[],
  min_total: null as number | null,
  max_total: null as number | null,
  min_rate: null as number | null,
  max_rate: null as number | null,
  min_hours: null as number | null,
  max_hours: null as number | null,
}
export type JobFilters = typeof defaultJobFilters
export function discoveryFilters(query: string, history: boolean, filters: JobFilters) {
  return jobFiltersSchema.parse({
    ...filters,
    customer: filters.customer.trim(),
    q: query.trim(),
    include_history: history,
  })
}

export type DiscoverJobsOptions = {
  force?: boolean
  onBackgroundUpdate?: (page: ReturnType<typeof parseJobs>) => void
}

export async function discoverJobs(
  client: SupabaseClient,
  session: Session,
  query: string,
  history: boolean,
  after: JobCursor | null,
  existing: readonly JobCard[],
  signal: AbortSignal,
  filters: JobFilters = defaultJobFilters,
  options: DiscoverJobsOptions = {},
) {
  const normalizedFilters = discoveryFilters(query, history, filters)
  const fetchPage = async (reqSignal: AbortSignal) => {
    const data = await sessionRequest(
      client,
      session,
      'job_discovery',
      {
        p_filters: normalizedFilters,
        p_projection: 'card',
        p_limit: 50,
        p_cursor: after,
      },
      reqSignal,
    )
    return parseJobs(data, after === null ? [] : existing)
  }
  if (after !== null) {
    return fetchPage(signal)
  }
  const logicalKey = `orders:job_discovery:${JSON.stringify(normalizedFilters)}`
  if (options.force) invalidatePortalQueriesForUser(session.user.id, logicalKey)
  const result = await swrPortalQuery(
    portalDomainKey(session.user.id, logicalKey),
    20_000,
    fetchPage,
    options.onBackgroundUpdate,
    signal,
  )
  if (existing.length > 0) {
    const seen = new Set(existing.map((item) => item.id))
    for (const item of result.items) {
      if (seen.has(item.id)) throw new Error('duplicate_job')
      seen.add(item.id)
    }
  }
  return result
}

export async function readJob(
  client: SupabaseClient,
  session: Session,
  selected: string,
  signal: AbortSignal,
  force = false,
) {
  const jobKey = id.parse(selected)
  return fetchPortalQuery(
    {
      userId: session.user.id,
      key: `orders:job_detail:${jobKey}`,
      ttlMs: 20_000,
      force,
      signal,
    },
    async (reqSignal) => {
      const data = await sessionRequest(client, session, 'job_detail', { p_job_id: jobKey }, reqSignal)
      return parseJob(data, selected)
    },
  )
}
