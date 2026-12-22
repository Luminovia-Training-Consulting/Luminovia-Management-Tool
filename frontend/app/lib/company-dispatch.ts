import { z } from 'zod'
import { companyClassDirectorySchema } from '../../shared/operations/company-class-directory'
import { isMeetingUrl, maxMeetingUrlLength } from '../../shared/operations/meeting-url'
import { companyAccess, type CompanyContext, type Company } from './company-directory'
import { scopedRpc } from './scoped-rpc'
import { assertCurrent } from './portal-setup'
export { maxMeetingUrlLength }
export type Dispatch = Awaited<ReturnType<typeof dispatch>>
export type ClassDraft = { id: string | null; name: string; meeting_url: string }
export type NewContact = { name: string; email: string; phone: string }
export type DispatchAction =
  | { kind: 'class'; draft: ClassDraft }
  | { kind: 'select'; id: string }
  | { kind: 'create'; contact: NewContact }
function target(ctx: CompanyContext, company: Company) {
  if (company.archived_at || (!companyAccess(ctx.permissions) && !ctx.companySelfService))
    throw new Error('denied')
  return { p_organisation_id: z.uuid().parse(company.id) }
}
function checked(company: Company, raw: unknown) {
  const data = companyClassDirectorySchema.parse(raw)
  if (data.contact_id && !data.contacts.some((c) => c.id === data.contact_id)) throw new Error('changed')
  for (const rows of [data.classes, data.contacts])
    if (new Set(rows.map((r) => r.id)).size !== rows.length) throw new Error('changed')
  return { ...data, organisation_id: company.id }
}
export async function dispatch(ctx: CompanyContext, company: Company) {
  return checked(company, await scopedRpc(ctx, 'company_class_directory', target(ctx, company)))
}
export function initialContact(directory: Dispatch) {
  return directory.contact_source === 'company_single' ? '' : (directory.contact_id ?? '')
}
export async function updateDispatch(
  ctx: CompanyContext,
  company: Company,
  review: Dispatch,
  action: DispatchAction,
  lms: boolean,
) {
  const scope = target(ctx, company)
  if (review.organisation_id !== company.id) throw new Error('denied')
  let raw: unknown
  if (action.kind === 'class') {
    const draft = action.draft
    if (!lms || (draft.id !== null && !review.classes.some((c) => c.id === draft.id)))
      throw new Error('denied')
    const url = draft.meeting_url.trim()
    if (url && !isMeetingUrl(url)) throw new Error('meeting')
    raw = await scopedRpc(ctx, 'save_company_dispatch_class', {
      ...scope,
      p_class_id: draft.id,
      p_name: z.string().trim().min(1).max(100).parse(draft.name),
      p_meeting_url: url,
    })
  } else if (action.kind === 'select') {
    const disable = action.id === 'none' && review.contact_source === 'company_single'
    if (!disable && action.id && !review.contacts.some((c) => c.id === action.id)) throw new Error('denied')
    raw = await scopedRpc(ctx, 'save_company_dispatch_settings', {
      ...scope,
      p_contact_id: disable ? null : action.id || null,
      p_new_contact: null,
    })
  } else {
    const contact = z
      .object({
        name: z.string().trim().min(1).max(120),
        phone: z.string().trim().max(50),
        email: z
          .string()
          .trim()
          .pipe(z.union([z.literal(''), z.email().max(254)])),
      })
      .parse(action.contact)
    raw = await scopedRpc(ctx, 'save_company_dispatch_settings', {
      ...scope,
      p_contact_id: null,
      p_new_contact: contact,
    })
  }
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  return checked(company, raw)
}
