import { DateTime } from 'luxon'
import { z } from 'zod'
import { ensureProgress, type DocumentCursor } from './profile'
import { requireAdminRoute, type AdminContext } from './admin'
import { scopedRpc } from './scoped-rpc'
import { assertCurrent } from './portal-setup'
const instant = z.iso.datetime({ offset: true })
const event = z.object({
  id: z.guid(),
  actor_name: z.string(),
  action: z.string(),
  created_at: instant,
  resource_id: z.guid().nullable(),
  resource_kind: z.string().optional(),
  changed_fields: z.array(z.string().nullable()).optional(),
  payment: z.object({ amount: z.string(), currency: z.string() }).optional(),
})
const windowShape = { from: instant, to: instant }
const page = z.object({
  ...windowShape,
  items: z.array(event).max(40),
  next_cursor: z.object({ at: instant, id: z.guid() }).nullable(),
  actions: z.array(z.string()),
  has_more: z.boolean(),
})
const exported = z.object({
  ...windowShape,
  format: z.literal('luminovia.audit.export'),
  version: z.literal(1),
  items: z.array(event).max(1000),
})
export type AuditPage = z.infer<typeof page>
export function initialFilter(zone: string) {
  const now = DateTime.now().setZone(zone)
  const today = now.isValid ? now : DateTime.utc()
  return {
    from: today.minus({ days: 30 }).toISODate()!,
    to: today.toISODate()!,
    zone: today.zoneName!,
    action: '',
    search: '',
  }
}
export function auditRange(draft: ReturnType<typeof initialFilter>) {
  const { zone } = draft
  const start = DateTime.fromISO(draft.from, { zone }).startOf('day')
  const last = DateTime.fromISO(draft.to, { zone }).startOf('day')
  const end = last.plus({ days: 1 }).startOf('day')
  if (
    !start.isValid ||
    !end.isValid ||
    start.toISODate() !== draft.from ||
    last.toISODate() !== draft.to ||
    end <= start ||
    end.diff(start, 'days').days > 93
  )
    throw new Error('range')
  return {
    p_from: start.toUTC().toISO()!,
    p_to: end.toUTC().toISO()!,
    p_search: z.string().trim().max(160).parse(draft.search),
    p_action: draft.action,
  }
}
type Window = ReturnType<typeof auditRange>
function checkWindow(
  data: { from: string; to: string; items: AuditPage['items'] },
  filter: Window,
  before?: DocumentCursor,
) {
  const from = Date.parse(filter.p_from),
    to = Date.parse(filter.p_to)
  if (Date.parse(data.from) !== from || Date.parse(data.to) !== to) throw new Error('window')
  let last = before
  for (const item of data.items) {
    if (
      Date.parse(item.created_at) < from ||
      Date.parse(item.created_at) >= to ||
      (filter.p_action && item.action !== filter.p_action)
    )
      throw new Error('window')
    const current = { at: item.created_at, id: item.id }
    ensureProgress(last, current)
    last = current
  }
  return last
}
export async function auditPage(ctx: AdminContext, filter: Window, before?: DocumentCursor) {
  requireAdminRoute(ctx, '/admin/audit')
  const data = page.parse(
    await scopedRpc(ctx, 'admin_audit_events', {
      ...filter,
      p_limit: 40,
      p_before_at: before?.at ?? null,
      p_before_id: before?.id ?? null,
    }),
  )
  const last = checkWindow(data, filter, before)
  const cursor = data.next_cursor
  if (
    !!cursor !== data.has_more ||
    (cursor && (!data.items.length || cursor.id !== last?.id || cursor.at !== last.at))
  )
    throw new Error('cursor')
  return data
}
export async function auditExport(ctx: AdminContext, filter: Window) {
  requireAdminRoute(ctx, '/admin/audit')
  const data = exported.parse(await scopedRpc(ctx, 'export_admin_audit_events', filter))
  checkWindow(data, filter)
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  return data
}
