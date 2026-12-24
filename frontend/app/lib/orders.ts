import { z } from 'zod'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { windowRows } from './agenda'
import { sessionRequest as request } from './order-request'
import { resolveCurrentSession } from './scoped-rpc'

const id = z.uuid()
const date = z.iso.datetime({ offset: true })
const slot = z.object({ id, claim_id: id, starts_at: date, ends_at: date, released_at: z.null() })
const claim = z.object({
  id,
  job_id: id,
  lecturer_id: id,
  status: z.literal('confirmed'),
  created_at: date,
  terms_version: z.number().int(),
  terms: z.string().nullish(),
  currency: z.enum(['EUR', 'AUD', 'USD', 'CHF']).optional(),
  amount: z.number().nonnegative().optional(),
  total_amount: z.number().nonnegative().optional(),
  rate_unit: z.string().optional(),
  assignment_sessions: z.array(slot).max(10000),
})
const document = z.object({
  id,
  job_id: id,
  owner_id: id,
  current_version_id: id.nullable(),
  scope: z.enum(['job_before', 'job_after']),
  original_name: z.string(),
  created_at: date,
  status: z.string(),
  deleted_at: z.null(),
})
const upcoming = z.array(z.object({ job_id: id, jobs: z.object({ title: z.string() }) })).max(100)
const titles = z.array(z.object({ id, title: z.string() })).max(1000)
const confirmedBoardLecturer = z.object({ id, display_name: z.string() })
const confirmedBoardItem = z
  .object({
    id,
    title: z.string(),
    course_run_id: id.nullable(),
    assigned_lecturers: z.array(confirmedBoardLecturer).default([]),
  })
  .transform((row): Order => ({
    id: row.id,
    title: row.title,
    course_run_id: row.course_run_id,
    assigned_lecturers: row.assigned_lecturers.map((person) => ({
      id: person.id,
      name: person.display_name,
    })),
  }))
const confirmedBoardPageSchema = z.object({
  items: z.array(confirmedBoardItem).max(100),
  has_more: z.boolean(),
  next_before_at: date.nullable(),
  next_before_id: id.nullable(),
  lecturers: z.array(confirmedBoardLecturer).max(500).default([]),
})
export type Order = {
  id: string
  title: string
  course_run_id?: string | null
  assigned_lecturers?: ReadonlyArray<{ id: string; name: string }>
}
export type ConfirmedBoardPageParams = {
  limit?: number
  before_at?: string | null
  before_id?: string | null
  search?: string | null
  lecturer_id?: string | null
}
export type ConfirmedBoardPageResult = z.infer<typeof confirmedBoardPageSchema>
export type Allocation = z.infer<typeof claim>
export type OrderFile = z.infer<typeof document>

export function canReadOrders(roles: readonly string[], permissions: readonly string[]) {
  return (
    roles.some((role) => role === 'lecturer' || role === 'senior_lecturer') ||
    permissions.includes('jobs.manage')
  )
}

export async function readConfirmedBoardPage(
  client: SupabaseClient,
  session: Session,
  permissions: readonly string[],
  params: ConfirmedBoardPageParams,
  signal: AbortSignal,
): Promise<ConfirmedBoardPageResult> {
  if (!permissions.includes('jobs.manage')) {
    throw Object.assign(new Error('order_access'), { code: '42501' })
  }
  const activeSession = (await resolveCurrentSession(client, session)).session
  const raw = await request(
    client,
    activeSession,
    'job_board_page',
    {
      p_limit: params.limit ?? 100,
      ...(params.before_at ? { p_before_at: params.before_at } : {}),
      ...(params.before_id ? { p_before_id: params.before_id } : {}),
      ...(params.search?.trim() ? { p_search: params.search.trim() } : {}),
      ...(params.lecturer_id ? { p_lecturer_id: params.lecturer_id } : {}),
      p_confirmed_only: true,
    },
    signal,
  )
  const data = confirmedBoardPageSchema.parse(raw)
  if (new Set(data.items.map((item) => item.id)).size !== data.items.length) {
    throw new Error('duplicate_order')
  }
  if (data.has_more && (!data.next_before_at || !data.next_before_id)) {
    throw new Error('order_cursor_invalid')
  }
  return data
}

export async function readOrders(
  client: SupabaseClient,
  session: Session,
  permissions: readonly string[],
  month: Date | null,
  signal: AbortSignal,
) {
  let activeSession = (await resolveCurrentSession(client, session)).session
  const actor = activeSession.user.id
  const roles = z
    .array(z.string())
    .parse(
      await request(client, activeSession, 'session_directory', { p_lookup: 'roles', user: actor }, signal),
    )
  if (!canReadOrders(roles, permissions)) throw Object.assign(new Error('order_access'), { code: '42501' })
  if (!month) {
    const rows = upcoming.parse(
      await request(client, activeSession, 'assignment_case_rows', { p_actor: actor }, signal),
    )
    const result = rows.map((row) => ({ id: row.job_id, title: row.jobs.title }))
    if (new Set(result.map((row) => row.id)).size !== result.length) throw new Error('duplicate_order')
    return result
  }
  const from = new Date(month.getFullYear(), month.getMonth(), 1)
  const to = new Date(month.getFullYear(), month.getMonth() + 1, 1)
  const slots = await windowRows(client, actor, 'assignments', from, to, signal)
  activeSession = (await resolveCurrentSession(client, activeSession)).session
  const jobs = [...new Set(slots.map((row) => id.parse(row.job)))]
  // Mixed company/lecturer calendars can include company appointments. Only
  // titles confirmed for this actor identify personal assignments.
  const found = new Map<string, string>()
  for (let offset = 0; offset < jobs.length; offset += 1000) {
    const keys = jobs.slice(offset, offset + 1000)
    const expected = new Set(keys)
    const records = titles.parse(
      await request(client, activeSession, 'assignment_job_titles', { p_job_ids: keys }, signal),
    )
    for (const row of records) {
      if (!expected.has(row.id) || found.has(row.id)) throw new Error('order_mismatch')
      found.set(row.id, row.title)
    }
  }
  return jobs.flatMap((key) => (found.has(key) ? [{ id: key, title: found.get(key)! }] : []))
}

export async function ownAllocation(
  client: SupabaseClient,
  session: Session,
  job: string,
  signal: AbortSignal,
) {
  const data = await request(
    client,
    session,
    'my_job_allocation',
    { p_actor: session.user.id, p_job_id: id.parse(job) },
    signal,
  )
  if (data === null) return null
  const row = claim.parse(data)
  const ids = new Set<string>()
  if (row.job_id !== job || row.lecturer_id !== session.user.id) throw new Error('order_mismatch')
  for (const entry of row.assignment_sessions) {
    if (
      entry.claim_id !== row.id ||
      ids.has(entry.id) ||
      Date.parse(entry.ends_at) <= Date.parse(entry.starts_at)
    )
      throw new Error('order_session')
    ids.add(entry.id)
  }
  row.assignment_sessions.sort((a, b) => Date.parse(a.starts_at) - Date.parse(b.starts_at))
  return row
}
export async function readAllocation(
  client: SupabaseClient,
  session: Session,
  job: string,
  signal: AbortSignal,
) {
  const allocation = await ownAllocation(client, session, job, signal)
  if (!allocation) throw new Error('order_mismatch')
  return allocation
}

export async function readOrderFiles(
  client: SupabaseClient,
  session: Session,
  allocation: Allocation,
  signal: AbortSignal,
) {
  if (allocation.lecturer_id !== session.user.id || allocation.status !== 'confirmed')
    throw new Error('order_mismatch')
  const rows: OrderFile[] = []
  const seen = new Set<string>()
  for (;;) {
    const before = rows.at(-1)
    const data = await request(
      client,
      session,
      'document_index',
      {
        p_lookup: 'page',
        owner: null,
        kind: null,
        job: allocation.job_id,
        before_at: before?.created_at ?? null,
        before_id: before?.id ?? null,
      },
      signal,
    )
    const files = z.array(document).max(250).parse(data)
    for (const file of files) {
      if (file.job_id !== allocation.job_id || seen.has(file.id)) throw new Error('order_document')
      seen.add(file.id)
      rows.push(file)
    }
    if (files.length < 250) return rows
  }
}

export function orderDownload(allocation: Allocation, file: OrderFile, actor: string) {
  if (
    allocation.status !== 'confirmed' ||
    allocation.lecturer_id !== actor ||
    file.job_id !== allocation.job_id ||
    file.status !== 'clean' ||
    !file.current_version_id ||
    file.deleted_at !== null
  )
    throw new Error('order_file')
  return { documentId: file.id, ownerId: file.owner_id, expectedVersionId: file.current_version_id }
}

const event = z.object({
  id,
  claim_id: id,
  event_type: z.enum(['cancelled', 'substituted_out', 'emergency_day_released']),
  created_at: date,
  job_claims: z.object({ job_id: id, jobs: z.object({ title: z.string() }) }),
})
export type AssignmentEvent = z.infer<typeof event>
export const eventLabels = {
  cancelled: 'Auftrag storniert',
  substituted_out: 'Auftrag übergeben',
  emergency_day_released: 'Krankmeldung · Tag freigegeben',
}
export async function assignmentHistory(
  client: SupabaseClient,
  session: Session,
  page: number,
  signal: AbortSignal,
) {
  const list = z
    .array(event)
    .max(26)
    .parse(
      await request(
        client,
        session,
        'assignment_case_rows',
        { p_actor: session.user.id, p_page: z.int().nonnegative().parse(page) },
        signal,
      ),
    )
  if (new Set(list.map((item) => item.id)).size !== list.length) throw new Error('duplicate_event')
  return { events: list.slice(0, 25), more: list.length === 26 }
}
