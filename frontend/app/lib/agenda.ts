import { z } from 'zod'
import type { SupabaseClient } from '@supabase/supabase-js'
const instant = z.iso.datetime({ offset: true })
const slot = z.object({ id: z.uuid(), starts_at: instant, ends_at: instant })
const shapes = {
  personal: slot.extend({ user_id: z.uuid(), title: z.string(), description: z.string() }),
  assignments: slot.extend({ job_claims: z.object({ job_id: z.uuid() }) }),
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
}

const courses = z.object({
  items: z
    .array(
      z.object({
        id: z.uuid(),
        course_templates: z.object({ title: z.string() }).nullable(),
        course_sessions: z.array(slot),
      }),
    )
    .max(250),
  next_after: z.uuid().nullable(),
})
const events = z.object({
  items: z
    .array(
      slot.extend({
        title: z.string(),
        description: z.string(),
        updated_at: instant,
        published: z.literal(true),
        archived_at: z.null(),
      }),
    )
    .max(100),
  has_more: z.boolean(),
  next_cursor: z.object({ at: instant, id: z.uuid() }).nullable(),
})
const metadata = z
  .array(z.object({ id: z.uuid(), title: z.string(), course_run_id: z.uuid().nullable() }))
  .max(1000)

async function request(
  client: SupabaseClient,
  name: string,
  params: Record<string, unknown>,
  signal: AbortSignal,
): Promise<unknown> {
  signal.throwIfAborted()
  const { data, error } = await client.rpc(name, params).abortSignal(signal)
  signal.throwIfAborted()
  if (error) throw error
  return data
}

export async function courseRows(client: SupabaseClient, from: Date, to: Date, signal: AbortSignal) {
  const result: Appointment[] = []
  const seen = new Set<string>()
  let after: string | undefined
  while (true) {
    const page = courses.parse(
      await request(
        client,
        'calendar_course_runs',
        {
          p_from: from.toISOString(),
          p_to: to.toISOString(),
          p_after_id: after,
        },
        signal,
      ),
    )
    for (const run of page.items) {
      if (seen.has(run.id)) throw new Error('Duplicate calendar run')
      seen.add(run.id)
      for (const session of run.course_sessions) {
        result.push({
          id: 'course-' + session.id,
          run: run.id,
          start: session.starts_at,
          end: session.ends_at,
          title: run.course_templates?.title || 'Kurstermin',
          description: '',
        })
      }
    }
    if (page.next_after === null) return result
    if (page.next_after !== page.items.at(-1)?.id) throw new Error('Invalid calendar course cursor')
    after = page.next_after
  }
}

export async function eventRows(client: SupabaseClient, from: Date, to: Date, signal: AbortSignal) {
  const result: Appointment[] = []
  const seen = new Set<string>()
  let before: { at: string; id: string } | null = null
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
      })
    }
    if (!page.has_more) return result
    const last = page.items.at(-1)
    before = page.next_cursor
    if (!before || before.id !== last?.id || before.at !== last.updated_at)
      throw new Error('Invalid publication cursor')
  }
}

export async function assignmentRows(
  client: SupabaseClient,
  actor: string,
  from: Date,
  to: Date,
  signal: AbortSignal,
) {
  const rows = await windowRows(client, actor, 'assignments', from, to, signal)
  const ids = [...new Set(rows.flatMap((row) => (row.job ? [row.job] : [])))]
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
    return job ? { ...row, title: job.title || row.title, run: job.course_run_id ?? undefined } : row
  })
}
export function localDay(date: Date, offset = 0) {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate() + offset)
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
      result.push({
        id: item.id,
        start: item.starts_at,
        end: item.ends_at,
        ...('title' in item
          ? { title: item.title, description: item.description }
          : { title: 'Bestätigter Auftrag', job: item.job_claims.job_id, description: '' }),
      })
    }
    if (!has_more) return result
  }
}
