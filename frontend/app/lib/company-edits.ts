import { z } from 'zod'
import {
  companyAccess,
  companyLimit,
  readCompanies,
  contactPage,
  type CompanyContext,
  type Company,
  type CompanyContact,
} from './company-directory'
import { scopedRpc } from './scoped-rpc'
import { invalidatePortalQueries } from './query-client'

export type CompanyDraft = {
  name: string
  country: string
  city: string
  industry: string
  time_zone: string
  tags: string
  notes: string
  phone: string
  email: string
  position: string
  archived: boolean
}
export function editFields(row?: Company | CompanyContact, notes = ''): CompanyDraft {
  const company = row && 'tags' in row ? row : undefined
  const contact = row && 'organisation_id' in row ? row : undefined
  return {
    name: row?.name ?? '',
    country: company?.country ?? '',
    city: company?.city ?? '',
    industry: company?.industry ?? '',
    time_zone: company?.time_zone ?? 'Europe/Berlin',
    tags: company?.tags.join(', ') ?? '',
    notes,
    phone: contact?.phone ?? '',
    email: contact?.email ?? '',
    position: contact?.position ?? '',
    archived: !!row?.archived_at,
  }
}
const text = (max: number) =>
  z
    .string()
    .max(max)
    .refine((v) => !v.includes('\0'))
const org = z.object({
  name: z.string().trim().min(1).max(200),
  country: text(100),
  city: text(120),
  industry: text(120),
  time_zone: z
    .string()
    .min(1)
    .max(128)
    .refine((value) => {
      try {
        new Intl.DateTimeFormat('de', { timeZone: value })
        return true
      } catch {
        return false
      }
    }),
  tags: z.array(text(60)).max(20),
  private_notes: text(8000),
  archived: z.boolean(),
})
const contact = z.object({
  name: z.string().trim().min(1).max(120),
  phone: text(50),
  position: text(120),
  email: z.union([z.literal(''), z.email().max(254)]),
  notes: text(4000),
  archived: z.boolean(),
})
export function companyPayload(fields: CompanyDraft, person: boolean) {
  return person
    ? contact.parse(fields)
    : org.parse({
        ...fields,
        tags: fields.tags
          .split(',')
          .map((tag) => tag.trim())
          .filter(Boolean),
        private_notes: fields.notes,
      })
}
export async function freshFields(ctx: CompanyContext, company?: Company, person?: CompanyContact) {
  if (!companyAccess(ctx.permissions) || (person && person.organisation_id !== company?.id))
    throw new Error('denied')
  if (!company) return editFields()
  let after: string | undefined
  for (;;) {
    if (person) {
      const data = await scopedRpc(ctx, 'organisation_directory', {
        p_lookup: 'contacts',
        company: company.id,
        after: after ?? null,
      })
      const rows = contactPage(data, company.id, after)
      const idx = rows.findIndex((row) => row.id === person.id)
      if (idx >= 0) {
        const notes = z.array(z.object({ notes: z.string().nullable() })).parse(data)[idx]?.notes
        return editFields(rows[idx], notes ?? '')
      }
      if (rows.length < companyLimit) break
      after = rows.at(-1)?.id
    } else {
      const rows = await readCompanies(ctx, after, true)
      const row = rows.find((item) => item.id === company.id)
      if (row) {
        const notes = z
          .string()
          .parse(await scopedRpc(ctx, 'organisation_directory', { p_lookup: 'notes', company: company.id }))
        return editFields(row, notes)
      }
      if (rows.length < companyLimit) break
      after = rows.at(-1)?.id
    }
  }
  throw new Error('changed')
}
export async function saveCompanyFields(
  ctx: CompanyContext,
  fields: CompanyDraft,
  original: CompanyDraft,
  company?: Company,
  person?: CompanyContact | null,
) {
  const isContact = person !== undefined
  if (!companyAccess(ctx.permissions) || (isContact && !company)) throw new Error('denied')
  const payload = companyPayload(fields, isContact)
  const key = isContact ? person?.id : company?.id
  if (
    key &&
    JSON.stringify(await freshFields(ctx, company, person ?? undefined)) !== JSON.stringify(original)
  )
    throw new Error('changed')
  const saved = z.uuid().parse(
    await scopedRpc(ctx, isContact ? 'save_organisation_contact' : 'save_organisation', {
      p_id: key ?? null,
      p_payload: payload,
      ...(isContact && { p_organisation_id: company!.id }),
    }),
  )
  if (key && key !== saved) throw new Error('changed')
  if (!isContact) invalidatePortalQueries('companies:')
  return saved
}
