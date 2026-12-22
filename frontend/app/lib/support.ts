import type {
  CreateSupportTicketInput,
  JsonValue,
  SupportInboxInput,
  UpdateSupportTicketInput,
} from '../../shared/generated/rust'
import { z } from 'zod'
import {
  newTicketSchema,
  supportCategories,
  supportStatuses,
  supportTicketDetailSchema,
  supportContextSchema,
  supportPageSchema,
  type Cursor,
  type SupportTicket,
  type SupportContext,
  type SupportAction,
} from '../../shared/support/schema'
import { scopedRpc as rpc, type RequestContext } from './scoped-rpc'
import { ensureProgress } from './profile'

export {
  supportCategories,
  supportStatuses,
  type CreateSupportTicketInput,
  type SupportInboxInput,
  type UpdateSupportTicketInput,
  type SupportTicket,
  type SupportContext,
  type Cursor,
}
export type Desk = RequestContext & { staff: boolean; context: SupportContext }
export type Draft = z.infer<typeof newTicketSchema>
export type Inbox = z.infer<typeof supportPageSchema>
export type Action = SupportAction
export const categories = {
  technical: 'Technik',
  account: 'Konto',
  assignment: 'Auftrag',
  scheduling: 'Termine',
  documents: 'Dokumente',
  contract: 'Vertrag',
  invoice: 'Rechnung',
  general: 'Allgemein',
  feature: 'Funktionswunsch',
}
export const states = {
  open: 'Offen',
  in_progress: 'In Bearbeitung',
  waiting_for_user: 'Rückmeldung ausstehend',
  resolved: 'Gelöst',
  closed: 'Geschlossen',
}
export const priorities = { low: 'Niedrig', normal: 'Normal', high: 'Hoch', urgent: 'Dringend' }
export const actions = {
  reply: 'Antworten',
  internal_note: 'Interne Notiz',
  status: 'Status ändern',
  assign: 'Zuweisung',
  priority: 'Priorität',
  links: 'Verknüpfungen',
  attach: 'Datei anhängen',
  reopen: 'Erneut öffnen',
  delete: 'Ticket löschen',
}
export const relations = [
  ['course_run_id', 'courses', 'Kurs'],
  ['claim_id', 'claims', 'Auftrag'],
  ['organisation_id', 'organisations', 'Unternehmen'],
] as const
export const transitions: Record<SupportTicket['status'], SupportTicket['status'][]> = {
  open: ['in_progress'],
  in_progress: ['waiting_for_user', 'resolved'],
  waiting_for_user: ['in_progress', 'resolved'],
  resolved: ['closed'],
  closed: [],
}
function manager(ctx: Desk) {
  return ctx.staff && ctx.permissions.includes('support.manage') && ctx.context.can_manage
}
function guard(ctx: Desk) {
  if (ctx.staff && !manager(ctx)) throw new Error('denied')
}
export async function desk(ctx: RequestContext, staff: boolean): Promise<Desk> {
  if (staff && !ctx.permissions.includes('support.manage')) throw new Error('denied')
  const context = supportContextSchema.parse(await rpc(ctx, 'support_context'))
  const result = { ...ctx, staff, context }
  guard(result)
  if (!staff) {
    context.report = []
    context.staff = []
  }
  return result
}
export async function inbox(ctx: Desk, search: string, status: string, before: Cursor) {
  guard(ctx)
  if (!['', ...supportStatuses, ...(ctx.staff ? ['active', 'finished'] : [])].includes(status))
    throw new Error('status')
  const result = supportPageSchema.parse(
    await rpc(ctx, 'support_inbox', {
      p_scope: ctx.staff ? 'staff' : 'own',
      p_search: search.trim().slice(0, 200),
      p_status: status,
      p_limit: 40,
      p_before_at: before?.at ?? null,
      p_before_id: before?.id ?? null,
    }),
  )
  let last = before ?? undefined
  for (const item of result.items) {
    if (!ctx.staff && !item.mine) throw new Error('denied')
    const current = { at: item.updated_at, id: item.id }
    ensureProgress(last, current)
    last = current
  }
  const next = result.next_cursor
  if (
    result.has_more !== !!next ||
    (next && (!result.items.length || next.id !== last?.id || next.at !== last.at))
  )
    throw new Error('cursor')
  return result
}
export async function ticket(ctx: Desk, id: string) {
  guard(ctx)
  const row = supportTicketDetailSchema.parse(
    await rpc(ctx, 'support_ticket', { p_ticket_id: z.uuid().parse(id) }),
  )
  if (row.id !== id || (ctx.staff && !row.can_manage)) throw new Error('denied')
  if (!ctx.staff) {
    if (!row.mine)
      throw new Error(
        row.can_manage && ctx.context.can_manage && ctx.permissions.includes('support.manage')
          ? 'staff_link'
          : 'denied',
      )
    row.can_manage = false
    row.messages = row.messages.filter((item) => !item.internal)
    row.attachments = row.attachments.filter((item) => !item.internal)
    row.events = row.events.filter((item) => !['internal_note', 'links'].includes(item.action))
  }
  return row
}
export function linkChanges(
  ctx: Desk,
  draft: Pick<Draft, 'course_run_id' | 'claim_id' | 'organisation_id'>,
  row?: SupportTicket,
) {
  const change: Record<string, string | null> = {}
  for (const [key, source] of relations) {
    const value = draft[key]
    if (row && value === (row[key] ?? '')) continue
    if (value && !ctx.context[source].some((entry) => entry.id === value)) throw new Error('denied')
    change[key] = value || null
  }
  return change
}
export async function createTicket(ctx: Desk, draft: Draft, key: string) {
  if (ctx.staff) throw new Error('denied')
  const payload = newTicketSchema.parse(draft)
  linkChanges(ctx, payload)
  return z
    .uuid()
    .parse(await rpc(ctx, 'create_support_ticket', { p_request_id: z.uuid().parse(key), p_payload: payload }))
}
export function permittedActions(ctx: Desk, row: SupportTicket) {
  guard(ctx)
  if (!ctx.staff && !row.mine) return []
  const open = row.status !== 'closed' && row.status !== 'resolved'
  const list: Action[] = open ? ['reply', 'attach'] : []
  if (row.can_reopen && !open) list.push('reopen')
  if (manager(ctx) && row.can_manage) {
    if (open) list.push('internal_note')
    if (transitions[row.status].length) list.push('status')
    list.push('assign', 'priority', 'links', 'delete')
  }
  return list
}
export type TicketEdit = {
  body: string
  reason: string
  status: string
  assignee: string
  priority: string
  internal: boolean
  course_run_id: string
  claim_id: string
  organisation_id: string
}
export function ticketDraft(row: SupportTicket): TicketEdit {
  return {
    body: '',
    reason: '',
    status: transitions[row.status][0] ?? '',
    assignee: row.assigned_to ?? '',
    priority: row.priority,
    internal: false,
    course_run_id: row.course_run_id ?? '',
    claim_id: row.claim_id ?? '',
    organisation_id: row.organisation_id ?? '',
  }
}
function actionBody(
  ctx: Desk,
  row: SupportTicket,
  action: Action,
  draft: TicketEdit,
  documentId?: string,
): { [key: string]: JsonValue } {
  if (!permittedActions(ctx, row).includes(action)) throw new Error('denied')
  switch (action) {
    case 'reply':
    case 'internal_note':
      return { body: z.string().trim().min(1).max(12000).parse(draft.body) }
    case 'assign':
      if (draft.assignee && !ctx.context.staff.some((entry) => entry.id === draft.assignee))
        throw new Error('denied')
      return { user_id: draft.assignee }
    case 'status':
    case 'reopen':
      if (action === 'status' && !transitions[row.status].some((state) => state === draft.status))
        throw new Error('transition')
      return {
        status: action === 'reopen' ? 'open' : draft.status,
        reason: z.string().trim().min(1).max(2000).parse(draft.reason),
      }
    case 'priority':
      return { priority: z.enum(['low', 'normal', 'high', 'urgent']).parse(draft.priority) }
    case 'links': {
      const changes = linkChanges(ctx, draft, row)
      if (!Object.keys(changes).length) throw new Error('no_changes')
      return { partial: true, ...changes }
    }
    case 'attach':
      if (draft.internal && (!manager(ctx) || !row.can_manage)) throw new Error('denied')
      return { document_id: z.uuid().parse(documentId), internal: draft.internal }
    case 'delete':
      return { reason: z.string().trim().min(5).max(2000).parse(draft.reason) }
  }
}
export async function updateTicket(
  ctx: Desk,
  row: SupportTicket,
  action: Action,
  draft: TicketEdit,
  keys: Map<string, string>,
  documentId?: string,
) {
  const payload = actionBody(ctx, row, action, draft, documentId)
  const signature = JSON.stringify([row.id, row.version, action, payload])
  const request = keys.get(signature) ?? crypto.randomUUID()
  keys.set(signature, request)
  const result = await rpc(ctx, 'update_support_ticket', {
    p_ticket_id: row.id,
    p_expected_version: row.version,
    p_request_id: request,
    p_action: action,
    p_payload: payload,
  })
  if (result !== row.id) throw new Error('changed')
}
export function supportFailure(error: unknown) {
  if (error instanceof z.ZodError)
    return 'Bitte prüfe die Eingaben (für eine Löschung sind mindestens 5 Zeichen Begründung erforderlich).'
  const code = (error as { code?: string })?.code
  if (code === 'PT409' || code === '40001')
    return 'Das Ticket wurde geändert. Bitte lade den aktuellen Stand und prüfe deine Eingaben.'
  if (code === '42501') return 'Für diese Aktion fehlt die Berechtigung.'
  if (code === '54000') return 'Anfragelimit erreicht. Versuche es später erneut.'
  if (error instanceof Error && error.message === 'no_changes') return 'Keine Verknüpfung geändert.'
  return 'Aktion nicht bestätigt. Bitte prüfe die Eingaben und den aktuellen Stand.'
}
