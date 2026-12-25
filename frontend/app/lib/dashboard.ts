import type { DashboardFinancialSummaryRow } from '../../shared/generated/rust'
import { z } from 'zod'

export type { DashboardFinancialSummaryRow }
import { hasJobStaffRole, hasTeachingRole } from '../../shared/auth/internal-capabilities'
import { jobDashboardSchema } from '../../shared/jobs/discovery-schema'
import { currencyCodes } from '../../shared/courses/currencies'
import {
  dashboardPreferencesSchema,
  preparationIds,
  preparationSchema,
  teachingDaySchema,
  type DashboardPreferences,
  type PreparationId,
  type TeachingDay,
} from '../../shared/settings/personal-schema'
import {
  courseOfferBadge,
  coursePhase,
  courseTitle,
  type CourseOfferBadge,
  type CourseSummary,
} from './course-library'
import { dashboardNextCoursePreparationSchema } from './course-readiness'
import { financeCurrencies } from './finance'
import { deCollator } from './format-cache'
import { invalidatePortalQueriesForUser, portalDomainKey, swrPortalQuery } from './query-client'
import { type ScopedRpc } from './scoped-rpc'

export type Dashboard = z.infer<typeof jobDashboardSchema>
export type DashboardStep = z.infer<typeof dashboardNextCoursePreparationSchema>
export type DashboardScope = ReturnType<typeof dashboardScope>
export type Lesson = TeachingDay['sessions'][number]
export type { TeachingDay, PreparationId }
export const dashboardFinancialSummarySchema = z.array(
  z.object({
    kind: z.enum(['platform', 'client', 'lecturer']),
    currency: z.enum(financeCurrencies),
    amount: z.number(),
    accepted_gross: z.number().nullable(),
    organisation_id: z.string().nullable(),
    organisation_name: z.string().nullable(),
  }),
)
export const DASHBOARD_SWR_TTL_MS = 60_000
export const DASHBOARD_LAYOUT_TTL_MS = 5 * 60_000
export const checklist: Record<PreparationId, string> = {
  materials_ready: 'Material vorbereitet',
  location_ready: 'Ort und Zugang geprüft',
  contact_ready: 'Kontakt geklärt',
}
export { preparationIds }

export function dashboardScope(roles: readonly string[], operations: boolean) {
  const staff = hasJobStaffRole(roles)
  const client = roles.includes('client')
  return {
    staff,
    client,
    company: client && !staff,
    teaching: hasTeachingRole(roles),
    manage: operations && staff,
    summary: client || staff,
  }
}
export async function readScope(
  rpc: ScopedRpc,
  actor: string,
  operations: boolean,
  roles?: readonly string[],
) {
  const resolved =
    roles ??
    z
      .array(z.string())
      .parse(await rpc('session_directory', { p_lookup: 'roles', user: z.uuid().parse(actor) }))
  return dashboardScope(resolved, operations)
}
export async function readLayout(rpc: ScopedRpc) {
  return dashboardPreferencesSchema.parse(await rpc('dashboard_preferences', {}))
}
export function displayedPanels(scope: DashboardScope, layout: DashboardPreferences) {
  return layout.widget_order.filter(
    (k) =>
      !layout.hidden_widgets.includes(k) &&
      (k === 'teaching_day' ? scope.teaching : k === 'followups' && (scope.company || scope.manage)),
  )
}

// The same route has distinct server projections for teachers, managers and company users.
// Counts cover the full authorised set even if there are no suggestions or just five dates.
// Optional actor keeps standalone direct callers (and dashboard.test.ts) cached; useScopedRead callers omit actor.
export async function readDashboard(
  rpc: ScopedRpc,
  scope: DashboardScope,
  actor?: string,
  onBackgroundUpdate?: (value: Dashboard) => void,
) {
  if (!scope.summary) throw new Error('denied')
  const load = async () => {
    const result = jobDashboardSchema.parse(await rpc('job_dashboard', {}))
    if (!scope.company && !scope.manage) result.management = null
    if (!scope.teaching) for (const date of result.next_assignments) date.accepted_fee = null
    return result
  }
  if (!actor) return load()
  const key = portalDomainKey(
    actor,
    `dashboard:job_dashboard:${scope.teaching}:${scope.company}:${scope.manage}`,
  )
  return swrPortalQuery(key, DASHBOARD_SWR_TTL_MS, load, onBackgroundUpdate)
}
export async function readFinancialSummary(
  rpc: ScopedRpc,
  actor: string,
  onBackgroundUpdate?: (value: DashboardFinancialSummaryRow[]) => void,
): Promise<DashboardFinancialSummaryRow[]> {
  const validActor = z.uuid().parse(actor)
  const key = portalDomainKey(validActor, 'dashboard:financial_summary')
  return swrPortalQuery(
    key,
    DASHBOARD_SWR_TTL_MS,
    async () => dashboardFinancialSummarySchema.parse(await rpc('dashboard_financial_summary', {})),
    onBackgroundUpdate,
  )
}
const fees = z
  .array(z.object({ job_id: z.uuid(), total_amount: z.number().nullable(), currency: z.enum(currencyCodes) }))
  .max(5)
export function missingFees(value: Dashboard | undefined) {
  return [
    ...new Set(value?.next_assignments.filter((s) => s.accepted_fee === undefined).map((s) => s.job.id)),
  ].sort()
}
export async function readFees(rpc: ScopedRpc, actor: string, ids: string[]) {
  if (!ids.length)
    return new Map<string, NonNullable<Dashboard['next_assignments'][number]['accepted_fee']>>()
  const validActor = z.uuid().parse(actor)
  const valid = z.array(z.uuid()).max(5).parse(ids)
  const lookup = new Map<string, NonNullable<Dashboard['next_assignments'][number]['accepted_fee']>>()
  const seen = new Set<string>()
  for (const row of fees.parse(await rpc('my_assignment_fees', { p_actor: validActor, p_job_ids: valid }))) {
    if (!valid.includes(row.job_id) || seen.has(row.job_id)) throw new Error('fee_scope')
    seen.add(row.job_id)
    if (row.total_amount !== null)
      lookup.set(row.job_id, { total_amount: row.total_amount, currency: row.currency })
  }
  return lookup
}
export function assignmentPreview(value: Dashboard, supplemental?: Awaited<ReturnType<typeof readFees>>) {
  return value.next_assignments.map(({ id, job, starts_at, ends_at, accepted_fee }) => ({
    id,
    job,
    starts_at,
    ends_at,
    fee: accepted_fee === undefined ? supplemental?.get(job.id) : accepted_fee,
  }))
}
export async function readNextStep(rpc: ScopedRpc, id: string) {
  const validId = z.uuid().parse(id)
  return dashboardNextCoursePreparationSchema.parse(
    await rpc('dashboard_next_course_preparation', { p_job_id: validId }),
  )
}
export async function readTeachingDay(rpc: ScopedRpc) {
  return teachingDaySchema.parse(await rpc('teaching_day', {}))
}
export async function changePreparation(
  rpc: ScopedRpc,
  current: TeachingDay,
  lesson: Lesson,
  item: PreparationId,
  done: boolean,
): Promise<TeachingDay> {
  if (
    !current.sessions.includes(lesson) ||
    !preparationIds.includes(item) ||
    lesson.preparation[item] === done
  )
    throw new Error('denied')
  const version = lesson.preparation.version
  const preparation = preparationSchema.parse(
    await rpc('save_teaching_preparation', {
      p_claim_id: lesson.claim_id,
      p_item: item,
      p_done: done,
      p_expected_version: version,
    }),
  )
  if (preparation.version <= version || preparation[item] !== done) throw new Error('stale_preparation')
  // The checklist belongs to the claim, not just to one of today's time slots.
  return {
    ...current,
    sessions: current.sessions.map((s) => (s.claim_id === lesson.claim_id ? { ...s, preparation } : s)),
  }
}
export function invalidateDashboardCache(
  actor: string,
  target: 'summary' | 'fees' | 'next' | 'teaching-day',
): void {
  if (!actor || !target) return
  if (target === 'summary') {
    invalidatePortalQueriesForUser(actor, 'sr:dashboard:summary')
    invalidatePortalQueriesForUser(actor, 'dashboard:job_dashboard:')
    return
  }
  if (target === 'fees') {
    invalidatePortalQueriesForUser(actor, 'sr:dashboard:fees')
    return
  }
  if (target === 'next') {
    invalidatePortalQueriesForUser(actor, 'sr:dashboard:next')
    return
  }
  invalidatePortalQueriesForUser(actor, 'sr:dashboard:teaching-day')
}

export interface OverviewCourseItem {
  id: string
  title: string
  phase: 'running' | 'upcoming' | 'unscheduled'
  organisationName: string | null
  nextSessionAt: string | null
  timeZone: string | null
  deliveryType: 'online' | 'onsite' | null
  offerLabel: string
  offerVariant: CourseOfferBadge['variant']
  published: boolean
}

const phaseOrder: Record<OverviewCourseItem['phase'], number> = {
  running: 0,
  upcoming: 1,
  unscheduled: 2,
}

function nextActiveSessionStart(row: CourseSummary, now: number): string | null {
  let bestAt: string | null = null
  let bestMs = Number.POSITIVE_INFINITY
  for (const slot of row.course_sessions) {
    const startMs = Date.parse(slot.starts_at)
    const endMs = Date.parse(slot.ends_at)
    if (!Number.isFinite(startMs) || !Number.isFinite(endMs) || endMs <= now) continue
    if (startMs < bestMs) {
      bestMs = startMs
      bestAt = slot.starts_at
    }
  }
  return bestAt
}

export function upcomingOverviewCourses(
  rows: readonly CourseSummary[],
  now = Date.now(),
  limit = 6,
): OverviewCourseItem[] {
  const projected: OverviewCourseItem[] = []
  for (const row of rows) {
    if (row.archived_at) continue
    const phase = coursePhase(row, now)
    if (phase === 'past') continue
    const offer = courseOfferBadge(row, now)
    projected.push({
      id: row.id,
      title: courseTitle(row),
      phase,
      organisationName: row.organisations?.name?.trim() || null,
      nextSessionAt: phase === 'unscheduled' ? null : nextActiveSessionStart(row, now),
      timeZone: row.time_zone,
      deliveryType: row.delivery_type,
      offerLabel: offer.label,
      offerVariant: offer.variant,
      published: row.published,
    })
  }
  projected.sort((a, b) => {
    const phaseDiff = phaseOrder[a.phase] - phaseOrder[b.phase]
    if (phaseDiff !== 0) return phaseDiff
    const aMs = a.nextSessionAt ? Date.parse(a.nextSessionAt) : Number.POSITIVE_INFINITY
    const bMs = b.nextSessionAt ? Date.parse(b.nextSessionAt) : Number.POSITIVE_INFINITY
    if (aMs !== bMs) return aMs - bMs
    return deCollator.compare(a.title, b.title) || a.id.localeCompare(b.id)
  })
  return projected.slice(0, Math.max(0, limit))
}
