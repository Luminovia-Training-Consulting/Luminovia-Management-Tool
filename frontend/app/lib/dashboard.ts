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
import { dashboardNextCoursePreparationSchema } from './course-readiness'
import { type ScopedRpc } from './scoped-rpc'

export type Dashboard = z.infer<typeof jobDashboardSchema>
export type DashboardStep = z.infer<typeof dashboardNextCoursePreparationSchema>
export type DashboardScope = ReturnType<typeof dashboardScope>
export type Lesson = TeachingDay['sessions'][number]
export type { TeachingDay, PreparationId }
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
export async function readDashboard(rpc: ScopedRpc, scope: DashboardScope) {
  if (!scope.summary) throw new Error('denied')
  const result = jobDashboardSchema.parse(await rpc('job_dashboard', {}))
  if (!scope.company && !scope.manage) result.management = null
  if (!scope.teaching) for (const date of result.next_assignments) date.accepted_fee = null
  return result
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
  const lookup = new Map<string, NonNullable<Dashboard['next_assignments'][number]['accepted_fee']>>()
  if (!ids.length) return lookup
  const valid = z.array(z.uuid()).max(5).parse(ids)
  const seen = new Set<string>()
  for (const row of fees.parse(
    await rpc('my_assignment_fees', { p_actor: z.uuid().parse(actor), p_job_ids: valid }),
  )) {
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
  return dashboardNextCoursePreparationSchema.parse(
    await rpc('dashboard_next_course_preparation', { p_job_id: z.uuid().parse(id) }),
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
