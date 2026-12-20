import { z } from 'zod'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { windowRows } from './agenda'
import { assertCurrent } from './portal-setup'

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
export type Order = { id: string; title: string }
export type Allocation = z.infer<typeof claim>
export type OrderFile = z.infer<typeof document>

export function canReadOrders(roles: readonly string[], permissions: readonly string[]) {
  return (
    roles.some((role) => role === 'lecturer' || role === 'senior_lecturer') ||
    (roles.includes('admin') && permissions.includes('jobs.manage'))
  )
}

async function request(
  client: SupabaseClient,
  session: Session,
  name: string,
  args: Record<string, unknown>,
  signal: AbortSignal,
) {
  signal.throwIfAborted()
  const { data, error } = await client
    .rpc(name, args)
    .setHeader('Authorization', 'Bearer ' + session.access_token)
    .abortSignal(signal)
  signal.throwIfAborted()
  if (error) throw error
  return data
}

export async function readOrders(
  client: SupabaseClient,
  session: Session,
  permissions: readonly string[],
  month: Date | null,
  signal: AbortSignal,
) {
  await assertCurrent(client, session)
  const actor = session.user.id
  const roles = z
    .array(z.string())
    .parse(await request(client, session, 'session_directory', { p_lookup: 'roles', user: actor }, signal))
  if (!canReadOrders(roles, permissions)) throw Object.assign(new Error('order_access'), { code: '42501' })
  if (!month) {
    const rows = upcoming.parse(
      await request(client, session, 'assignment_case_rows', { p_actor: actor }, signal),
    )
    const result = rows.map((row) => ({ id: row.job_id, title: row.jobs.title }))
    if (new Set(result.map((row) => row.id)).size !== result.length) throw new Error('duplicate_order')
    return result
  }
  const from = new Date(month.getFullYear(), month.getMonth(), 1)
  const to = new Date(month.getFullYear(), month.getMonth() + 1, 1)
  const slots = await windowRows(client, actor, 'assignments', from, to, signal)
  const jobs = [...new Set(slots.map((row) => id.parse(row.job)))]
  // Mixed company/lecturer calendars can include company appointments. Only
  // titles confirmed for this actor identify personal assignments.
  const found = new Map<string, string>()
  for (let offset = 0; offset < jobs.length; offset += 1000) {
    const keys = jobs.slice(offset, offset + 1000)
    const expected = new Set(keys)
    const records = titles.parse(
      await request(client, session, 'assignment_job_titles', { p_job_ids: keys }, signal),
    )
    for (const row of records) {
      if (!expected.has(row.id) || found.has(row.id)) throw new Error('order_mismatch')
      found.set(row.id, row.title)
    }
  }
  return jobs.flatMap((key) => (found.has(key) ? [{ id: key, title: found.get(key)! }] : []))
}

export async function readAllocation(
  client: SupabaseClient,
  session: Session,
  job: string,
  signal: AbortSignal,
) {
  const row = claim.parse(
    await request(
      client,
      session,
      'my_job_allocation',
      { p_actor: session.user.id, p_job_id: id.parse(job) },
      signal,
    ),
  )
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
  return row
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
      { p_lookup: 'page', job: allocation.job_id, before_at: before?.created_at, before_id: before?.id },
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
