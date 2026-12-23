import { z } from 'zod'
import { hasCourseJsonTransferRole } from '../../shared/auth/internal-capabilities'
import { companyColumns, contactColumns } from '../../shared/operations/company-columns'
import { maxAttendanceImportRows } from '../../shared/operations/table-limit'
import {
  companyAccess,
  companyLimit,
  contactPage,
  type CompanyContext,
  type Company,
} from './company-directory'
import { companyPayload, editFields, freshFields } from './company-edits'
import { previewTable, transferRow, downloadTable } from './table-transfer'
import { scopedRpc } from './scoped-rpc'
import { readProfileRoles } from './profile'
import { assertCurrent } from './portal-setup'
export { companyColumns, contactColumns, maxAttendanceImportRows as pageSize }
function allowed(ctx: CompanyContext, company?: Company) {
  if (!companyAccess(ctx.permissions) || company?.archived_at) throw new Error('denied')
}
export async function directoryTransferAccess(ctx: CompanyContext) {
  allowed(ctx)
  const roles = await readProfileRoles(ctx.client, ctx.session, ctx.signal)
  ctx.signal.throwIfAborted()
  await assertCurrent(ctx.client, ctx.session)
  if (!hasCourseJsonTransferRole(roles)) throw new Error('denied')
  return { admin: roles.some((role) => role === 'admin' || role === 'owner') }
}
export function directoryPreview(file: File, company?: Company) {
  const scope = company?.id ?? null
  return previewTable(file, company ? contactColumns : companyColumns, (fields) => ({
    scope,
    data: companyPayload(
      { ...editFields(), ...fields, notes: fields.private_notes ?? fields.notes ?? '', archived: false },
      !!company,
    ),
  }))
}
export type DirectoryRow = Awaited<ReturnType<typeof directoryPreview>>[number]
export async function importDirectory(ctx: CompanyContext, company: Company | undefined, row: DirectoryRow) {
  allowed(ctx, company)
  const scope = company?.id ?? null
  if (scope !== row.payload.scope) throw new Error('denied')
  await transferRow(ctx, company ? 'contact' : 'company', scope, { ...row, payload: row.payload.data })
}
export async function exportCompany(ctx: CompanyContext, company: Company) {
  allowed(ctx, company)
  await directoryTransferAccess(ctx)
  if (company.tags.some((tag) => tag.includes(','))) throw new Error('JSON_TAG_SEPARATOR')
  const draft = await freshFields(ctx, company)
  if (draft.archived || draft.name !== company.name || draft.tags !== company.tags.join(', '))
    throw new Error('changed')
  companyPayload(draft, false)
  const values = { ...draft, private_notes: draft.notes }
  await downloadTable(ctx, 'company', companyColumns, 'json', [companyColumns.map((key) => values[key])])
}
export async function exportContacts(
  ctx: CompanyContext,
  company: Company,
  ids: readonly string[],
  part: number,
) {
  allowed(ctx, company)
  if (!ids.length || ids.length > maxAttendanceImportRows || new Set(ids).size !== ids.length)
    throw new Error('changed')
  await directoryTransferAccess(ctx)
  const wanted = new Set(ids)
  const rows = new Map<string, string[]>()
  let after: string | undefined
  do {
    const page = await scopedRpc(ctx, 'organisation_directory', {
      p_lookup: 'contacts',
      company: company.id,
      after: after ?? null,
    })
    const data = contactPage(page, company.id, after)
    const noteRows = z.array(z.object({ notes: z.string().nullable() })).parse(page)
    for (const [index, entry] of data.entries()) {
      if (!wanted.has(entry.id)) continue
      if (entry.archived_at) throw new Error('changed')
      const notes = noteRows[index]?.notes ?? ''
      const draft = editFields(entry, notes)
      companyPayload(draft, true)
      rows.set(
        entry.id,
        contactColumns.map((key) => draft[key]),
      )
    }
    after = data.length === companyLimit ? data.at(-1)?.id : undefined
  } while (after && rows.size < ids.length)
  if (rows.size !== ids.length) throw new Error('changed')
  await downloadTable(
    ctx,
    'company-contacts-' + part,
    contactColumns,
    'json',
    ids.map((id) => rows.get(id)!),
  )
}
