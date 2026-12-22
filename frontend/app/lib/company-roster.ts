import type {
  CompanyLecturerBlocksInput,
  CompanyLecturerRosterInput,
  SetCompanyLecturerBlockInput,
  SetCompanyLecturerInput,
} from '../../shared/generated/rust'
import { z } from 'zod'
import {
  companyLecturerBlock,
  companyLecturerBlocks,
  lecturerBlockSearch,
  type CompanyLecturerBlock,
} from '../../shared/operations/company-lecturer-block-schema'
import { companyAccess, type CompanyContext, type ActiveCompany } from './company-directory'
import { scopedRpc, type ScopedRpc } from './scoped-rpc'
import { assertCurrent } from './portal-setup'
const lecturer = z.object({ id: z.uuid(), display_name: z.string() })
const roster = z.object({ can_add: z.boolean(), members: z.array(lecturer), candidates: z.array(lecturer) })
export type Roster = Awaited<ReturnType<typeof readRoster>>
export type Restrictions = z.infer<typeof companyLecturerBlocks>
export type {
  CompanyLecturerBlock,
  CompanyLecturerBlocksInput,
  CompanyLecturerRosterInput,
  SetCompanyLecturerBlockInput,
  SetCompanyLecturerInput,
}
export function isBlockConflict(error: unknown): boolean {
  if (!error || typeof error !== 'object') return false
  const record = error as {
    code?: unknown
    message?: unknown
    status?: unknown
    context?: unknown
  }
  const contextStatus =
    record.context && typeof record.context === 'object' && 'status' in record.context
      ? (record.context as { status?: unknown }).status
      : undefined
  return (
    record.code === 'PT409' ||
    record.code === '40001' ||
    record.message === 'revision_conflict' ||
    record.status === 409 ||
    contextStatus === 409
  )
}
function scope(ctx: CompanyContext, company: ActiveCompany) {
  if (company.archived_at || (!companyAccess(ctx.permissions) && !ctx.companySelfService))
    throw new Error('denied')
  return { p_organisation_id: z.uuid().parse(company.id) }
}
export async function readRoster(ctx: CompanyContext, company: ActiveCompany) {
  const data = roster.parse(await scopedRpc(ctx, 'company_lecturer_roster', scope(ctx, company)))
  const entries = [...data.members, ...data.candidates]
  if (new Set(entries.map((row) => row.id)).size !== entries.length) throw new Error('changed')
  return { ...data, organisation_id: company.id, candidates: data.can_add ? data.candidates : [] }
}
export async function changeRoster(
  ctx: CompanyContext,
  company: ActiveCompany,
  previous: Roster,
  id: string,
  remove: boolean,
) {
  const rows = remove ? previous.members : previous.candidates
  if (
    previous.organisation_id !== company.id ||
    (!remove && !previous.can_add) ||
    !rows.some((r) => r.id === id)
  )
    throw new Error('denied')
  await scopedRpc(ctx, 'set_company_lecturer', {
    ...scope(ctx, company),
    p_lecturer_id: id,
    p_remove: remove,
  })
  await assertCurrent(ctx.client, ctx.session)
}
export async function restrictions(ctx: CompanyContext, company: ActiveCompany, search: string) {
  const result = companyLecturerBlocks.parse(
    await scopedRpc(ctx, 'company_lecturer_blocks', {
      ...scope(ctx, company),
      p_search: lecturerBlockSearch.parse(search.trim()),
    }),
  )
  if (
    result.organisation_id !== company.id ||
    new Set(result.rows.map((row) => row.lecturer_id)).size !== result.rows.length
  )
    throw new Error('changed')
  return result
}
export async function setRestriction(
  ctx: CompanyContext,
  company: ActiveCompany,
  previous: Restrictions,
  entry: CompanyLecturerBlock,
) {
  if (!previous.can_write || previous.organisation_id !== company.id || !previous.rows.includes(entry))
    throw new Error('denied')
  const saved = companyLecturerBlock.parse(
    await scopedRpc(ctx, 'set_company_lecturer_block', {
      ...scope(ctx, company),
      p_lecturer_id: entry.lecturer_id,
      p_blocked: !entry.blocked,
      p_expected_version: entry.version,
    }),
  )
  if (
    saved.lecturer_id !== entry.lecturer_id ||
    saved.version !== entry.version + 1 ||
    saved.blocked === entry.blocked
  )
    throw new Error('changed')
  await assertCurrent(ctx.client, ctx.session)
}
export type LecturerBlockOutcome = 'blocked' | 'already_blocked' | 'unavailable'
export async function blockLecturerForCompany(
  rpc: ScopedRpc,
  organisationId: string,
  lecturerId: string,
  lecturerName: string,
): Promise<LecturerBlockOutcome> {
  const org = z.uuid().parse(organisationId)
  const target = z.uuid().parse(lecturerId)
  const search = lecturerBlockSearch.parse(lecturerName.trim().slice(0, 120))
  const list = companyLecturerBlocks.parse(
    await rpc('company_lecturer_blocks', { p_organisation_id: org, p_search: search }),
  )
  if (!list.can_write || list.organisation_id !== org) return 'unavailable'
  const entry = list.rows.find((row) => row.lecturer_id === target)
  if (!entry) return 'unavailable'
  if (entry.blocked) return 'already_blocked'
  const saved = companyLecturerBlock.parse(
    await rpc('set_company_lecturer_block', {
      p_organisation_id: org,
      p_lecturer_id: entry.lecturer_id,
      p_blocked: true,
      p_expected_version: entry.version,
    }),
  )
  if (saved.lecturer_id !== target || saved.version !== entry.version + 1 || !saved.blocked)
    throw new Error('changed')
  return 'blocked'
}
