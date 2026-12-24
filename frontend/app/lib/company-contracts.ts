import type { OrganisationContractsInput, ReviewOrganisationContractInput } from '../../shared/generated/rust'
import { z } from 'zod'
import type { CompanyContext } from './company-directory'
import { withReadRetry } from './read-retry'
import { scopedReadRpc, scopedRpc } from './scoped-rpc'
import { assertCurrent } from './portal-setup'
import { ensureProgress } from './profile'

export type { OrganisationContractsInput, ReviewOrganisationContractInput }

const id = z.uuid()
const company = z.object({ id, name: z.string() })
const contract = z.object({
  id,
  file_name: z.string(),
  created_at: z.iso.datetime({ offset: true }),
  approved: z.boolean(),
  active: z.boolean(),
  valid_until: z.iso.date().nullable(),
})
const page = z.object({ items: z.array(contract).max(30), has_more: z.boolean(), can_review: z.boolean() })
export type CompanyContract = z.infer<typeof contract>
export type ContractCompany = z.infer<typeof company> & { archived_at?: string | null }
export async function membershipCompanies(ctx: CompanyContext) {
  const { client, session, signal } = ctx
  const links = z
    .array(z.object({ organisation_id: id }))
    .parse(
      await scopedReadRpc(ctx, 'organisation_directory', { p_lookup: 'memberships', user: session.user.id }),
    )
  const ids = [...new Set(links.map((row) => row.organisation_id))]
  const companies: ContractCompany[] = []
  for (let index = 0; index < ids.length; index += 50) {
    const subset = ids.slice(index, index + 50)
    await assertCurrent(client, session)
    signal.throwIfAborted()
    const data = await withReadRetry(
      async () => {
        const { data, error, status } = await client
          .rpc('client_organisations')
          .in('id', subset)
          .setHeader('Authorization', 'Bearer ' + session.access_token)
          .abortSignal(signal)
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
    const rows = z.array(company).parse(data)
    if (rows.some((row) => !subset.includes(row.id))) throw new Error('company_mismatch')
    companies.push(...rows)
  }
  return companies
}
export function managerContracts(ctx: CompanyContext) {
  return ctx.permissions.includes('contracts.manage') && ctx.permissions.includes('organisations.manage')
}
export async function companyContracts(ctx: CompanyContext, organisation: string, last?: CompanyContract) {
  const result = page.parse(
    await scopedReadRpc(ctx, 'organisation_contracts', {
      p_organisation_id: id.parse(organisation),
      p_before_at: last?.created_at ?? null,
      p_before_id: last?.id ?? null,
    }),
  )
  if (result.has_more && !result.items.length) throw new Error('invalid_cursor')
  for (const item of result.items) {
    ensureProgress(last && { at: last.created_at, id: last.id }, { at: item.created_at, id: item.id })
    last = item
  }
  return result
}
export async function reviewContract(
  ctx: CompanyContext,
  org: ContractCompany,
  record: CompanyContract,
  approved: boolean,
  until: string,
) {
  if (org.archived_at || !managerContracts(ctx)) throw new Error('denied')
  let last: CompanyContract | undefined
  for (;;) {
    const page = await companyContracts(ctx, org.id, last)
    if (!page.can_review) throw new Error('denied')
    const fresh = page.items.find((item) => item.id === record.id)
    if (fresh) {
      if (
        fresh.approved !== record.approved ||
        fresh.valid_until !== record.valid_until ||
        fresh.file_name !== record.file_name
      )
        throw new Error('changed')
      break
    }
    if (!page.has_more) throw new Error('changed')
    last = page.items.at(-1)
  }
  await scopedRpc(ctx, 'review_organisation_contract', {
    p_organisation_id: org.id,
    p_document_id: record.id,
    p_approved: approved,
    p_valid_until: approved && until ? z.iso.date().parse(until) : null,
  })
}
