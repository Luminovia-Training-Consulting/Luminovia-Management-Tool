import type { JsonValue } from '../../shared/generated/rust'
import { z } from 'zod'
import {
  enquiryDetailSchema,
  enquiryPageSchema,
  enquiryContextSchema,
  enquiryStatuses,
  nextEnquiryStatuses,
  type EnquiryAction,
  type Enquiry,
  type EnquiryContext,
  type Cursor,
} from '../../shared/enquiries/schema'
import type { ScopedRpc } from './scoped-rpc'
export { enquiryStatuses, nextEnquiryStatuses, type Enquiry, type EnquiryContext, type Cursor }
export const statuses = {
  received: 'Eingegangen',
  reviewing: 'In Prüfung',
  awaiting_customer: 'Wartet auf Rückmeldung',
  converted: 'In Kurs übernommen',
  closed: 'Abgeschlossen',
}
export const choices = {
  assign: 'Zuständigkeit ändern',
  status: 'Status ändern',
  note: 'Notiz ergänzen',
  link_customer: 'Unternehmen zuordnen',
  create_customer: 'Unternehmen anlegen',
  unlink_course: 'Kursverknüpfung lösen',
  convert: 'Kursentwurf erstellen',
} satisfies Record<EnquiryAction, string>
export type Decision = { action: EnquiryAction; value: string; note: string }
export type EnquiryFilter = { term: string; status: string; cursor: Cursor }
const key = z.uuid()
export function permittedActions(row: Enquiry, ctx: EnquiryContext, canPlan: boolean) {
  const result: EnquiryAction[] = ['assign', 'note']
  if (nextEnquiryStatuses(row.status).length) result.push('status')
  if (!row.course_run_id) {
    result.push('link_customer')
    if (!row.organisation_id) result.push('create_customer')
    else if (
      ctx.can_convert &&
      canPlan &&
      ['received', 'reviewing', 'awaiting_customer'].includes(row.status)
    )
      result.push('convert')
  } else if (canPlan && ctx.can_convert && row.can_unlink_course && row.status === 'converted')
    result.push('unlink_course')
  return result
}
export async function fetchEnquiries(rpc: ScopedRpc, { term, status, cursor }: EnquiryFilter) {
  const text = term.trim()
  if (text.includes('\0') || Array.from(text).length > 200 || (status && !Object.hasOwn(statuses, status)))
    throw new Error('invalid_filter')
  const page = enquiryPageSchema.parse(
    await rpc('enquiry_inbox', {
      p_search: text,
      p_status: status,
      p_before_at: cursor?.at ?? null,
      p_before_id: cursor?.id ?? null,
      p_limit: 40,
    }),
  )
  if (page.has_more && (!page.next_cursor || !page.items.length || page.next_cursor.id === cursor?.id))
    throw new Error('invalid_cursor')
  return { items: page.items, next: page.has_more ? page.next_cursor : null }
}
export async function fetchEnquiry(rpc: ScopedRpc, id: string) {
  const row = enquiryDetailSchema.parse(await rpc('enquiry_detail', { p_enquiry_id: key.parse(id) }))
  if (row.id !== id) throw new Error('denied')
  return row
}
export async function fetchDirectory(rpc: ScopedRpc) {
  return enquiryContextSchema.parse(await rpc('enquiry_context', {}))
}

export function enquiryInput(
  row: Enquiry,
  ctx: EnquiryContext,
  canPlan: boolean,
  decision: Decision,
): { [key: string]: JsonValue } | null {
  const { action, value } = decision
  const note = decision.note.trim()
  if (!permittedActions(row, ctx, canPlan).includes(action)) return null
  if (
    ['status', 'note', 'unlink_course'].includes(action) &&
    (!note || note.includes('\0') || Array.from(note).length > 4000)
  )
    return null
  switch (action) {
    case 'status':
      return nextEnquiryStatuses(row.status).some((status) => status === value)
        ? { status: value, reason: note }
        : null
    case 'assign':
      return !value || ctx.staff.some((item) => item.id === value) ? { user_id: value } : null
    case 'note':
      return { note }
    case 'create_customer':
      return {}
    case 'link_customer':
      return ctx.organisations.some((org) => org.id === value) ? { organisation_id: value } : null
    case 'unlink_course':
      return { run_id: row.course_run_id, reason: note }
    case 'convert':
      return { enquiry_id: row.id, version: row.version }
  }
}
const draftSchema = z.object({
  id: key,
  revision: z.number().int().positive(),
  state: z.literal('editing'),
  from_enquiry: z.literal(true).optional(),
})
export async function decideEnquiry(
  rpc: ScopedRpc,
  row: Enquiry,
  ctx: EnquiryContext,
  canPlan: boolean,
  decision: Decision,
  requestId: string,
) {
  const data = enquiryInput(row, ctx, canPlan, decision)
  if (!data) throw new Error('denied')
  key.parse(requestId)
  if (decision.action === 'convert') {
    const draft = draftSchema.parse(
      await rpc('course_creator_draft_action', {
        p_action: 'start_enquiry',
        p_draft_id: requestId,
        p_expected_revision: 0,
        p_payload: data,
      }),
    )
    return '/courses?creator=' + draft.id
  }
  const id = key.parse(
    await rpc('manage_enquiry', {
      p_enquiry_id: row.id,
      p_action: decision.action,
      p_payload: data,
      p_expected_version: row.version,
      p_request_id: requestId,
    }),
  )
  if (id !== row.id) throw new Error('unexpected_receipt')
  return null
}
