import { z } from 'zod'
import { globalEventSchema, type GlobalEvent } from '../../shared/calendar/publications-schema'
import type { SupabaseClient } from '@supabase/supabase-js'
import { withReadRetry } from './read-retry'
import type { ScopedRpcArgTuple } from './scoped-rpc'
import { abortSignalAny, abortSignalTimeout } from './abort-signal'
const instant = z.iso.datetime({ offset: true })
const slot = z.object({ id: z.uuid(), starts_at: instant, ends_at: instant })
const shapes = {
  personal: slot.extend({
    user_id: z.uuid(),
    title: z.string(),
    description: z.string().nullish(),
    meeting_url: z.string().nullish(),
    time_zone: z.string().nullish(),
    edit_version: z.number().int().positive().optional(),
    recurrence_series_id: z.uuid().nullish(),
  }),
  assignments: slot.extend({
    job_claims: z.object({
      job_id: z.uuid(),
      title: z.string().nullable().optional(),
      course_run_id: z.uuid().nullable().optional(),
      organisation_id: z.uuid().nullish(),
      organisation_name: z.string().nullish(),
      customer_name_fallback: z.string().nullish(),
    }),
  }),
}
export interface Appointment {
  id: string
  start: string
  end: string
  title: string
  description: string
  job?: string
  run?: string
  published?: boolean
  customer?: boolean
  event?: GlobalEvent
  personal?: { owner: string; version?: number; meeting: string; series?: string }
  context?: string
  topics?: string[]
}

const events = z.object({
  items: z
    .array(
      slot.extend({
        title: z.string(),
        description: z.string(),
        updated_at: instant,
        published: z.literal(true),
        archived_at: z.null(),
        time_zone: z.string().optional(),
        link_url: z.string().optional(),
        version: z.int().optional(),
      }),
    )
    .max(100),
  has_more: z.boolean(),
  next_cursor: z.object({ at: instant, id: z.uuid() }).nullable(),
})
const courses = z.object({
  items: z
    .array(
      z.object({
        id: z.uuid(),
        course_templates: z
          .object({
            title: z.string(),
            course_template_topics: z
              .array(
                z.object({ topics: z.object({ label_de: z.string(), label_en: z.string() }).nullable() }),
              )
              .optional(),
          })
          .nullable(),
        organisations: z.object({ name: z.string() }).nullish(),
        organisation_id: z.uuid().nullish(),
        lecturers: z.array(z.object({ display_name: z.string() })).optional(),
        course_sessions: z.array(slot),
      }),
    )
    .max(250),
  next_after: z.uuid().nullable(),
  events: events.nullish(),
})
export type CourseCalendarPage = z.infer<typeof courses>
export type EventCalendarPage = z.infer<typeof events>

export interface CourseRowsOptions {
  includeEvents?: boolean
  firstPage?: Promise<CourseCalendarPage>
}

export interface EventRowsOptions {
  bundledFirstPage?: Promise<CourseCalendarPage>
}

const metadata = z
  .array(
    z.object({
      id: z.uuid(),
      title: z.string(),
      course_run_id: z.uuid().nullable(),
      organisation_id: z.uuid().nullish(),
      organisation_name: z.string().nullish(),
      customer_name_fallback: z.string().nullish(),
    }),
  )
  .max(1000)

const REQUEST_TIMEOUT_MS = 20_000

function request<R extends string>(
  client: SupabaseClient,
  name: R,
  params: ScopedRpcArgTuple<R>[0],
  signal: AbortSignal,
): Promise<unknown>
function request(
  client: SupabaseClient,
  name: string,
  params: Record<string, unknown> | undefined,
  signal: AbortSignal,
): Promise<unknown> {
  return withReadRetry(
    async () => {
      // A slow read fails visibly after the timeout, a caller abort still stays silent.
      const guarded = abortSignalAny([signal, abortSignalTimeout(REQUEST_TIMEOUT_MS)])
      const { data, error, status } = await client.rpc(name, params ?? {}).abortSignal(guarded)
      signal.throwIfAborted()
      if (error) {
        throw typeof error === 'object' && error !== null && status !== undefined
          ? Object.assign(error, { status })
          : error
      }
      return data
    },
    { signal },
  )
}

export async function fetchCalendarFirstPage(
  client: SupabaseClient,
  from: Date,
  to: Date,
  signal: AbortSignal,
): Promise<CourseCalendarPage> {
  const data = await request(
    client,
    'calendar_course_runs',
    {
      p_from: from.toISOString(),
      p_to: to.toISOString(),
      p_include_events: true,
    },
    signal,
  )
  return courses.parse(data)
}

function attachSharedSignal(
  entry: { controller: AbortController; consumers: Set<AbortSignal>; promise: Promise<CourseCalendarPage> },
  signal: AbortSignal,
): Promise<CourseCalendarPage> {
  entry.consumers.add(signal)
  return new Promise<CourseCalendarPage>((resolve, reject) => {
    const onAbort = () => {
      entry.consumers.delete(signal)
      if (entry.consumers.size === 0) {
        entry.controller.abort(signal.reason)
      }
      reject(signal.reason ?? new DOMException('Aborted', 'AbortError'))
    }
    signal.addEventListener('abort', onAbort, { once: true })
    entry.promise.then(
      (value) => {
        signal.removeEventListener('abort', onAbort)
        entry.consumers.delete(signal)
        resolve(value)
      },
      (error) => {
        signal.removeEventListener('abort', onAbort)
        entry.consumers.delete(signal)
        reject(error)
      },
    )
  })
}

export function createCalendarBundleLoader(client: SupabaseClient) {
  const inflight = new Map<
    string,
    {
      controller: AbortController
      consumers: Set<AbortSignal>
      promise: Promise<CourseCalendarPage>
    }
  >()
  function windowKey(from: Date, to: Date): string {
    return `${from.toISOString()}|${to.toISOString()}`
  }
  return {
    loadFirstPage(from: Date, to: Date, signal: AbortSignal): Promise<CourseCalendarPage> {
      signal.throwIfAborted()
      const key = windowKey(from, to)
      let entry = inflight.get(key)
      if (!entry) {
        const controller = new AbortController()
        const consumers = new Set<AbortSignal>()
        const promise = fetchCalendarFirstPage(client, from, to, controller.signal).finally(() => {
          if (inflight.get(key)?.promise === promise) {
            inflight.delete(key)
          }
        })
        entry = { controller, consumers, promise }
        inflight.set(key, entry)
      }
      return attachSharedSignal(entry, signal)
    },
    getInflight(from: Date, to: Date, signal: AbortSignal): Promise<CourseCalendarPage> | undefined {
      const entry = inflight.get(windowKey(from, to))
      if (!entry) return undefined
      signal.throwIfAborted()
      return attachSharedSignal(entry, signal)
    },
  }
}

export async function courseRows(
  client: SupabaseClient,
  from: Date,
  to: Date,
  signal: AbortSignal,
  options?: CourseRowsOptions,
) {
  const result: Appointment[] = []
  const seen = new Set<string>()
  let after: string | undefined
  let isFirstPage = true
  while (true) {
    const page =
      isFirstPage && options?.firstPage
        ? await options.firstPage
        : courses.parse(
            await request(
              client,
              'calendar_course_runs',
              {
                p_from: from.toISOString(),
                p_to: to.toISOString(),
                p_after_id: after,
                ...(isFirstPage && options?.includeEvents ? { p_include_events: true } : {}),
              },
              signal,
            ),
          )
    signal.throwIfAborted()
    isFirstPage = false
    for (const run of page.items) {
      if (seen.has(run.id)) throw new Error('Duplicate calendar run')
      seen.add(run.id)
      const context = [
        run.organisations?.name,
        ...new Set(run.lecturers?.map((person) => person.display_name)),
      ]
        .filter(Boolean)
        .join(' · ')
      const topics = run.course_templates?.course_template_topics?.flatMap(({ topics }) =>
        topics ? [topics.label_de || topics.label_en] : [],
      )
      for (const session of run.course_sessions) {
        result.push({
          id: 'course-' + session.id,
          run: run.id,
          ...(run.organisation_id ? { customer: true } : {}),
          start: session.starts_at,
          end: session.ends_at,
          title: run.course_templates?.title || 'Kurstermin',
          description: '',
          context,
          topics,
        })
      }
    }
    if (page.next_after === null) return result
    if (page.next_after !== page.items.at(-1)?.id) throw new Error('Invalid calendar course cursor')
    after = page.next_after
  }
}

function appendEventPage(page: EventCalendarPage, seen: Set<string>, result: Appointment[]): void {
  for (const event of page.items) {
    if (seen.has(event.id)) throw new Error('Duplicate calendar publication')
    seen.add(event.id)
    result.push({
      id: event.id,
      title: event.title,
      description: event.description,
      start: event.starts_at,
      end: event.ends_at,
      published: true,
      event: globalEventSchema.safeParse(event).data,
    })
  }
}

export async function eventRows(
  client: SupabaseClient,
  from: Date,
  to: Date,
  signal: AbortSignal,
  options?: EventRowsOptions,
) {
  const result: Appointment[] = []
  const seen = new Set<string>()
  let before: { at: string; id: string } | null = null
  if (options?.bundledFirstPage) {
    let bundled: EventCalendarPage | undefined
    try {
      const firstCoursePage = await options.bundledFirstPage
      signal.throwIfAborted()
      if ('events' in firstCoursePage && firstCoursePage.events != null) {
        bundled = firstCoursePage.events
      }
    } catch {
      signal.throwIfAborted()
      // Fall back to standalone global_calendar_events when the bundled read fails.
    }
    if (bundled) {
      appendEventPage(bundled, seen, result)
      if (!bundled.has_more) return result
      const last = bundled.items.at(-1)
      before = bundled.next_cursor
      if (!before || before.id !== last?.id || before.at !== last.updated_at)
        throw new Error('Invalid publication cursor')
    }
  }
  while (true) {
    const page = events.parse(
      await request(
        client,
        'global_calendar_events',
        {
          p_from: from.toISOString(),
          p_to: to.toISOString(),
          p_manage: false,
          p_search: '',
          p_limit: 100,
          p_before_at: before?.at ?? null,
          p_before_id: before?.id ?? null,
        },
        signal,
      ),
    )
    appendEventPage(page, seen, result)
    if (!page.has_more) return result
    const last = page.items.at(-1)
    before = page.next_cursor
    if (!before || before.id !== last?.id || before.at !== last.updated_at)
      throw new Error('Invalid publication cursor')
  }
}

const FALLBACK_ASSIGNMENT_TITLE = 'Bestätigter Auftrag'

export async function assignmentRows(
  client: SupabaseClient,
  actor: string,
  from: Date,
  to: Date,
  signal: AbortSignal,
) {
  const rows = await windowRows(client, actor, 'assignments', from, to, signal)
  const ids = [
    ...new Set(
      rows.flatMap((row) =>
        row.job && (!row.title || row.title === FALLBACK_ASSIGNMENT_TITLE) ? [row.job] : [],
      ),
    ),
  ]
  const jobs = new Map<string, z.infer<typeof metadata>[number]>()
  for (let offset = 0; offset < ids.length; offset += 1000) {
    try {
      const page = metadata.parse(
        await request(
          client,
          'assignment_calendar_metadata',
          { p_job_ids: ids.slice(offset, offset + 1000) },
          signal,
        ),
      )
      for (const job of page) jobs.set(job.id, job)
    } catch {
      // If the optional job lookup fails the confirmed appointment stays visible.
      signal.throwIfAborted()
      break
    }
  }
  return rows.map((row) => {
    const job = row.job && jobs.get(row.job)
    if (!job) return row
    const orgName = job.organisation_name?.trim() || job.customer_name_fallback?.trim()
    const run = job.course_run_id ?? row.run
    return {
      ...row,
      title: job.title.trim() || row.title,
      ...(run ? { run } : {}),
      ...(orgName ? { context: orgName } : {}),
      ...(job.organisation_id || orgName ? { customer: true } : {}),
    }
  })
}

/** Deduplicate multi-claim assignment slots sharing the same job, start, and end timestamps. */
export function deduplicateAgendaRows(rows: Appointment[]): Appointment[] {
  const result: Appointment[] = []
  const slotIndex = new Map<string, number>()
  for (const row of rows) {
    if (!row.job) {
      result.push(row)
      continue
    }
    const key = `${row.job}:${Date.parse(row.start)}:${Date.parse(row.end)}`
    const existingIdx = slotIndex.get(key)
    if (existingIdx === undefined) {
      slotIndex.set(key, result.length)
      result.push(row)
      continue
    }
    const existing = result[existingIdx]!
    result[existingIdx] = {
      ...existing,
      ...row,
      title: row.title && row.title !== FALLBACK_ASSIGNMENT_TITLE ? row.title : existing.title || row.title,
      run: row.run ?? existing.run,
      context: row.context || existing.context,
      customer: row.customer || existing.customer,
    }
  }
  return result
}
export function localDay(date: Date, offset = 0) {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate() + offset)
}
export function dayKey(date: Date) {
  return [
    String(date.getFullYear()).padStart(4, '0'),
    String(date.getMonth() + 1).padStart(2, '0'),
    String(date.getDate()).padStart(2, '0'),
  ].join('-')
}
export function calendarDate(input: unknown) {
  if (typeof input !== 'string' || !z.iso.date().safeParse(input).success) return
  const date = new Date(input + 'T00:00')
  if (dayKey(date) === input) return date
  return undefined
}
export function runCalendar(run: string, start: string) {
  return { path: '/calendar', query: { day: dayKey(new Date(start)), scope: 'courses', run } }
}
export function filterAgenda(rows: Appointment[], search: string, run?: string) {
  const words = search.toLocaleLowerCase('de').trim().split(/\s+/).filter(Boolean)
  if (!words.length && !run) return rows
  return rows.filter((row) => {
    if (run && row.run !== run) return false
    const text = [row.title, row.description, row.context, ...(row.topics ?? [])]
      .join(' ')
      .toLocaleLowerCase('de')
    return words.every((word) => text.includes(word))
  })
}
export async function windowRows(
  client: SupabaseClient,
  actor: string,
  kind: keyof typeof shapes,
  from: Date,
  to: Date,
  signal: AbortSignal,
) {
  const page = z.object({ items: z.array(shapes[kind]).max(250), has_more: z.boolean() })
  const result: Appointment[] = []
  const seen = new Set<string>()
  while (true) {
    const previous = result.at(-1)
    const data = await request(
      client,
      'personal_calendar_window',
      {
        p_actor: actor,
        p_kind: kind,
        p_from: from.toISOString(),
        p_to: to.toISOString(),
        p_after_at: previous?.start,
        p_after_id: previous?.id,
      },
      signal,
    )
    const { items, has_more } = page.parse(data)
    if (!items.length && has_more) throw new Error('Empty calendar cursor')
    for (const item of items) {
      if (seen.has(item.id) || ('user_id' in item && item.user_id !== actor))
        throw new Error('Inconsistent calendar window')
      seen.add(item.id)
      if ('title' in item) {
        result.push({
          id: item.id,
          start: item.starts_at,
          end: item.ends_at,
          title: item.title,
          description: item.description ?? '',
          personal: {
            owner: item.user_id,
            version: item.edit_version,
            meeting: item.meeting_url ?? '',
            series: item.recurrence_series_id ?? undefined,
          },
        })
      } else {
        const orgName =
          item.job_claims.organisation_name?.trim() || item.job_claims.customer_name_fallback?.trim()
        result.push({
          id: item.id,
          start: item.starts_at,
          end: item.ends_at,
          title: item.job_claims.title?.trim() || FALLBACK_ASSIGNMENT_TITLE,
          job: item.job_claims.job_id,
          ...(item.job_claims.course_run_id ? { run: item.job_claims.course_run_id } : {}),
          ...(orgName ? { context: orgName } : {}),
          ...(item.job_claims.organisation_id || orgName ? { customer: true } : {}),
          description: '',
        })
      }
    }
    if (!has_more) return result
  }
}
