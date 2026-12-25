import { z } from 'zod'
import { companyAccess, type ActiveCompany, type CompanyContext } from './company-directory'
import { fetchPortalQuery, invalidatePortalQueries } from './query-client'
import { scopedRpc } from './scoped-rpc'
import { safeRandomUuid } from './random-uuid'

const id = z.uuid()
const instant = z.iso.datetime({ offset: true })

export const managedParticipantSchema = z.object({
  user_id: id,
  luminovia_user_id: z.string(),
  display_name: z.string(),
  joined_at: instant,
  version: z.number().int().positive(),
  company_reference: z.string().nullable(),
  class_id: id.nullable(),
  class_name: z.string().nullable(),
})

export const participantAccessSchema = z.object({
  organisation_id: id,
  standard_enabled: z.boolean(),
  premium_enabled: z.boolean().optional(),
})

export const participantClassOptionSchema = z.object({
  id,
  name: z.string(),
  meeting_url: z.string().nullable().optional(),
})

export const assignableCourseSchema = z.object({
  run_id: id,
  title: z.string(),
  time_zone: z.string(),
  starts_at: instant.nullable(),
  ends_at: instant.nullable(),
})

export const assignableCoursesPageSchema = z.object({
  items: z.array(assignableCourseSchema),
  has_more: z.boolean(),
})

export type ManagedParticipant = z.infer<typeof managedParticipantSchema>
export type ParticipantAccess = z.infer<typeof participantAccessSchema>
export type ParticipantClassOption = z.infer<typeof participantClassOptionSchema>
export type AssignableCourse = z.infer<typeof assignableCourseSchema>
export type AssignableCoursesPage = z.infer<typeof assignableCoursesPageSchema>

export type ParticipantErrorKind = 'denied' | 'conflict' | 'invalid' | 'unavailable'

export function classifyParticipantError(error: unknown): ParticipantErrorKind {
  if (error instanceof Error && ['denied', 'session_changed'].includes(error.message)) return 'denied'
  const code = error && typeof error === 'object' && 'code' in error ? String(error.code) : ''
  if (code === '42501' || code === 'PT401' || code === 'PT403') return 'denied'
  if (code === 'PT409' || code === '40001' || code === '23505') return 'conflict'
  if (code === '22023' || code === 'PT400') return 'invalid'
  return 'unavailable'
}

function assertParticipantAccess(ctx: CompanyContext, company: ActiveCompany) {
  if (company.archived_at || (!ctx.permissions.includes('courses.manage') && !ctx.companySelfService)) {
    throw new Error('denied')
  }
  return id.parse(company.id)
}

function invalidateCompanyParticipants(orgId: string) {
  invalidatePortalQueries(`company-participant-list:${orgId}`)
  invalidatePortalQueries(`company-participant-access:${orgId}`)
  invalidatePortalQueries(`company-class-dir:${orgId}`)
}

export async function readParticipantAccess(
  ctx: CompanyContext,
  company: ActiveCompany,
): Promise<ParticipantAccess> {
  const orgId = assertParticipantAccess(ctx, company)
  const access = await fetchPortalQuery(
    {
      userId: ctx.session.user.id,
      key: `company-participant-access:${orgId}`,
      ttlMs: 30_000,
      signal: ctx.signal,
    },
    async (signal) =>
      participantAccessSchema.parse(
        await scopedRpc({ ...ctx, signal }, 'company_participant_access', { p_organisation_id: orgId }),
      ),
  )
  if (access.organisation_id !== orgId) throw new Error('denied')
  return access
}

export async function readManagedParticipants(
  ctx: CompanyContext,
  company: ActiveCompany,
): Promise<ManagedParticipant[]> {
  const orgId = assertParticipantAccess(ctx, company)
  // Run access and participants in parallel to eliminate the sequential waterfall while preserving denied semantics.
  const [accessResult, rowsResult] = await Promise.allSettled([
    readParticipantAccess(ctx, company),
    fetchPortalQuery(
      {
        userId: ctx.session.user.id,
        key: `company-participant-list:${orgId}`,
        ttlMs: 15_000,
        signal: ctx.signal,
      },
      async (signal) =>
        z
          .array(managedParticipantSchema)
          .parse(await scopedRpc({ ...ctx, signal }, 'company_participants', { p_organisation_id: orgId })),
    ),
  ])
  if (accessResult.status === 'rejected') throw accessResult.reason
  if (!accessResult.value.standard_enabled) throw new Error('denied')
  if (rowsResult.status === 'rejected') throw rowsResult.reason
  const rows = rowsResult.value
  if (new Set(rows.map((row) => row.user_id)).size !== rows.length) {
    throw new Error('company_duplicate_member')
  }
  return rows
}

export async function readParticipantClasses(
  ctx: CompanyContext,
  company: ActiveCompany,
): Promise<ParticipantClassOption[]> {
  if (company.archived_at || (!companyAccess(ctx.permissions) && !ctx.companySelfService)) return []
  const orgId = id.parse(company.id)
  return fetchPortalQuery(
    {
      userId: ctx.session.user.id,
      key: `company-class-dir:${orgId}`,
      ttlMs: 30_000,
      signal: ctx.signal,
    },
    async (signal) => {
      const raw = await scopedRpc({ ...ctx, signal }, 'company_class_directory', {
        p_organisation_id: orgId,
      })
      return z.object({ classes: z.array(participantClassOptionSchema) }).parse(raw).classes
    },
  )
}

export async function requestParticipantLink(
  ctx: CompanyContext,
  company: ActiveCompany,
  luminoviaUserId: string,
  requestId: string = safeRandomUuid(),
): Promise<{ status: string }> {
  const orgId = assertParticipantAccess(ctx, company)
  const code = z
    .string()
    .transform((v) => v.trim().toUpperCase())
    .pipe(
      z
        .string()
        .min(1)
        .max(32)
        .refine((v) => !v.includes('\0')),
    )
    .parse(luminoviaUserId)
  const raw = await scopedRpc(ctx, 'request_company_participant_link', {
    p_organisation_id: orgId,
    p_luminovia_user_id: code,
    p_request_id: id.parse(requestId),
  })
  invalidateCompanyParticipants(orgId)
  return z.object({ status: z.string() }).parse(raw)
}

export async function setParticipantClass(
  ctx: CompanyContext,
  company: ActiveCompany,
  participant: Pick<ManagedParticipant, 'user_id' | 'version'>,
  classId: string | null,
): Promise<void> {
  const orgId = assertParticipantAccess(ctx, company)
  await scopedRpc(ctx, 'set_company_participant_class', {
    p_organisation_id: orgId,
    p_user_id: id.parse(participant.user_id),
    p_expected_version: z.number().int().positive().parse(participant.version),
    p_class_id: classId ? id.parse(classId) : null,
  })
  invalidateCompanyParticipants(orgId)
}

export async function setParticipantReference(
  ctx: CompanyContext,
  company: ActiveCompany,
  participant: Pick<ManagedParticipant, 'user_id' | 'version'>,
  reference: string | null,
): Promise<{ company_reference: string | null; version: number }> {
  const orgId = assertParticipantAccess(ctx, company)
  const trimmed = reference?.trim() ?? ''
  const normalized = trimmed.length ? z.string().min(1).max(64).parse(trimmed) : null
  const raw = await scopedRpc(ctx, 'set_company_participant_reference', {
    p_organisation_id: orgId,
    p_user_id: id.parse(participant.user_id),
    p_expected_version: z.number().int().positive().parse(participant.version),
    p_reference: normalized,
  })
  invalidateCompanyParticipants(orgId)
  return z
    .object({ company_reference: z.string().nullable(), version: z.number().int().positive() })
    .parse(raw)
}

export async function readAssignableCourses(
  ctx: CompanyContext,
  company: ActiveCompany,
  userId: string,
  search = '',
  offset = 0,
  limit = 30,
): Promise<AssignableCoursesPage> {
  const orgId = assertParticipantAccess(ctx, company)
  const raw = await scopedRpc(ctx, 'company_participant_assignable_courses', {
    p_organisation_id: orgId,
    p_user_id: id.parse(userId),
    p_search: search.trim().slice(0, 200),
    p_limit: Math.min(Math.max(limit, 1), 100),
    p_offset: Math.max(offset, 0),
  })
  return assignableCoursesPageSchema.parse(raw)
}

export async function assignParticipantCourses(
  ctx: CompanyContext,
  company: ActiveCompany,
  userId: string,
  runIds: readonly string[],
): Promise<{ enrolled: string[]; unchanged: string[] }> {
  const orgId = assertParticipantAccess(ctx, company)
  const uniqueIds = z
    .array(id)
    .min(1)
    .max(50)
    .parse([...new Set(runIds)])
  const raw = await scopedRpc(ctx, 'assign_company_participant_courses', {
    p_organisation_id: orgId,
    p_user_id: id.parse(userId),
    p_run_ids: uniqueIds,
  })
  invalidateCompanyParticipants(orgId)
  return z.object({ enrolled: z.array(id), unchanged: z.array(id) }).parse(raw)
}

export async function removeParticipant(
  ctx: CompanyContext,
  company: ActiveCompany,
  participant: Pick<ManagedParticipant, 'user_id' | 'version'>,
  requestId: string = safeRandomUuid(),
): Promise<{ status: string; organisation_id: string; user_id: string; version: number }> {
  const orgId = assertParticipantAccess(ctx, company)
  const raw = await scopedRpc(ctx, 'remove_company_participant', {
    p_organisation_id: orgId,
    p_user_id: id.parse(participant.user_id),
    p_request_id: id.parse(requestId),
    p_expected_version: z.number().int().positive().parse(participant.version),
  })
  invalidateCompanyParticipants(orgId)
  return z
    .object({
      status: z.string(),
      organisation_id: id,
      user_id: id,
      version: z.number().int().positive(),
    })
    .parse(raw)
}
