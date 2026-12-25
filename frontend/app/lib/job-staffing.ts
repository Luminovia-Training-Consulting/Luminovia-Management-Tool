import { z } from 'zod'
import type { JobDetail } from './jobs'
import { fetchPortalQuery } from './query-client'
import type { ScopedRpc } from './scoped-rpc'
import type { Retry } from './job-management'
const id = z.uuid(),
  instant = z.iso.datetime({ offset: true })
const contact = z.object({ name: z.string(), email: z.string().nullable(), phone: z.string().nullable() })
const dispatch = z.object({
  contact: contact.nullable(),
  classes: z.array(z.object({ id, name: z.string(), meeting_url: z.string().nullable() })),
})
const allocation = z.object({
  id,
  lecturer_id: id,
  lecturer_name: z.string(),
  status: z.enum(['confirmed', 'cancelled']),
  created_at: instant,
  can_cancel: z.boolean(),
  events: z
    .array(z.object({ type: z.string(), created_at: instant, reason: z.string().nullable() }))
    .nullish(),
})
const lifecycle = z.object({
  version: z.number().int().positive(),
  can_manage: z.boolean(),
  can_edit: z.boolean(),
  can_edit_metadata: z.boolean().optional(),
  can_edit_dispatch: z.boolean().optional(),
  can_duplicate: z.boolean(),
  can_assign_unpublished: z.boolean().optional(),
  confirmed_count: z.number().int().nonnegative().optional(),
  replaceable_claim_ids: z.array(id).optional(),
  organisation_id: id.nullish(),
  class_id: id.nullish(),
  class_name: z.string().nullish(),
  meeting_url: z.string().nullish(),
  dispatch_contact: contact.nullish(),
  claims: z.array(allocation),
})
export type Lifecycle = z.infer<typeof lifecycle>
export type Booking = z.infer<typeof allocation>
const denied = (): never => {
  throw Object.assign(new Error('job_denied'), { code: '42501' })
}
const candidate = z.object({
  id,
  name: z.string(),
  eligibility: z.string(),
  terms_version: z.int().positive(),
  match_reasons: z.array(z.string()).optional(),
  quote: z.object({ currency: z.string(), amount: z.number(), total_amount: z.number() }).nullable(),
})
export type Candidate = z.infer<typeof candidate>
const reason = z.string().trim().min(5).max(1000)
export type StaffingJob = Pick<JobDetail, 'id' | 'status' | 'dispatch_only'> &
  Partial<Pick<JobDetail, 'claim_deadline' | 'job_sessions' | 'capacity' | 'confirmed_count'>>
export function assignmentRights(info: Lifecycle, job: StaffingJob, actor: string) {
  const assigned = !!info.confirmed_count || info.claims.some((c) => c.status === 'confirmed')
  const cancelled = info.claims.some((c) => c.status === 'cancelled')
  const manager = !job.dispatch_only && info.can_manage
  return {
    assign: manager && !assigned && (job.status === 'published' || !!info.can_assign_unpublished),
    replace: (claim: Booking) =>
      manager && claim.status === 'confirmed' && !!info.replaceable_claim_ids?.includes(claim.id),
    cancel: (claim: Booking) =>
      manager && claim.status === 'confirmed' && claim.can_cancel && claim.lecturer_id !== actor,
    duplicate: manager && info.can_duplicate,
    reopen: manager && cancelled && !assigned && job.status !== 'published',
    dispatch: !!info.can_edit_dispatch && !!info.organisation_id,
  }
}
export function jobBlockingReasons(job: StaffingJob, info?: Lifecycle, isReplacement = false): string[] {
  const reasons: string[] = []
  if (job.status === 'archived') {
    reasons.push('Dieser Auftrag ist archiviert.')
    return reasons
  }
  const confirmed = info?.confirmed_count ?? job.confirmed_count ?? 0
  if (
    !isReplacement &&
    (job.status === 'filled' || (job.capacity !== undefined && confirmed >= job.capacity))
  ) {
    reasons.push('Alle Plätze dieses Auftrags sind bereits belegt.')
  }
  if (job.job_sessions !== undefined) {
    if (!job.job_sessions.length) {
      reasons.push('Dieser Auftrag hat noch keine Termine.')
    } else if (!isReplacement) {
      const firstStart = Math.min(...job.job_sessions.map((slot) => Date.parse(slot.starts_at)))
      if (Number.isFinite(firstStart) && firstStart <= Date.now()) {
        reasons.push('Der erste Termin dieses Auftrags liegt bereits in der Vergangenheit.')
      }
    }
  }
  if (!isReplacement && job.claim_deadline && Date.parse(job.claim_deadline) <= Date.now()) {
    reasons.push('Die Annahmefrist dieses Auftrags ist bereits abgelaufen.')
  }
  if (!isReplacement && job.status === 'draft' && info && !info.can_assign_unpublished) {
    reasons.push('Dieser Auftrag ist noch ein Entwurf und nicht veröffentlicht.')
  }
  return reasons
}
export const eligibility: Record<string, string> = {
  eligible: 'Zuweisbar',
  not_eligible: 'Nicht zuweisbar',
  prerequisite_missing: 'Vertrag oder Lebenslauf fehlt',
  exception_available: 'Vertragsausnahme möglich',
  conflict: 'Terminkonflikt',
  filled: 'Bereits besetzt',
  unavailable: 'Nicht verfügbar',
  terms_changed: 'Konditionen geändert',
  already_assigned: 'Bereits zugewiesen',
  quote_unavailable: 'Honorar nicht verfügbar',
}
export const matchReasons: Record<string, string> = {
  subject: 'Thema',
  format: 'Format',
  weekdays: 'Wochentage',
  hours: 'Uhrzeit',
  urgent: 'Vertretung',
}
export async function readJobLifecycleRaw(
  request: ScopedRpc,
  jobId: string,
  actor: string,
  force = false,
): Promise<unknown> {
  const key = id.parse(jobId)
  return fetchPortalQuery(
    {
      userId: actor,
      key: `orders:job_lifecycle:${key}`,
      ttlMs: 15_000,
      force,
    },
    () => request('job_lifecycle', { p_job_id: key }),
  )
}
export async function inspectStaffing(request: ScopedRpc, job: StaffingJob, actor: string) {
  const info = lifecycle.parse(await readJobLifecycleRaw(request, job.id, actor))
  const options =
    assignmentRights(info, job, actor).dispatch && info.organisation_id
      ? dispatch.parse(
          await request('job_dispatch_options', {
            p_job_id: job.id,
            p_organisation_id: info.organisation_id,
          }),
        )
      : undefined
  return { info, options, actor, job }
}
export type Staffing = Awaited<ReturnType<typeof inspectStaffing>>
function ensureTarget(state: Staffing, replace?: string) {
  const rights = assignmentRights(state.info, state.job, state.actor)
  if (replace ? !state.info.claims.some((c) => c.id === replace && rights.replace(c)) : !rights.assign)
    return denied()
}
export async function candidates(request: ScopedRpc, state: Staffing, search: string, replace?: string) {
  ensureTarget(state, replace)
  const p_search = z.string().trim().max(200).parse(search)
  const rows = z
    .array(candidate)
    .parse(
      await (replace
        ? request('job_replacement_candidates', { p_claim_id: replace, p_search })
        : request('manual_assignment_candidates', { p_job_id: state.job.id, p_search })),
    )
  if (new Set(rows.map((r) => r.id)).size !== rows.length) throw new Error('conflict')
  return rows
}
export type AssignmentReview = {
  people: Candidate[]
  chosen: string
  exception: boolean
  replace?: string
  reason: string
}
export function assignmentCommand(state: Staffing, review: AssignmentReview, key: Retry) {
  ensureTarget(state, review.replace)
  const person = review.people.find((p) => p.id === review.chosen)
  if (!person) return denied()
  const exception = person.eligibility === 'exception_available' && !review.replace && review.exception
  if (!exception && person.eligibility !== 'eligible') return denied()
  const method = review.replace
    ? 'replace_job_lecturer'
    : exception
      ? 'manual_assign_job_with_exception'
      : 'manual_assign_job'
  const values = {
    p_lecturer_id: person.id,
    p_terms_version: person.terms_version,
    p_expected_job_version: state.info.version,
    ...(review.replace
      ? { p_claim_id: review.replace, p_reason: reason.parse(review.reason) }
      : { p_job_id: state.job.id }),
  }
  return { method, args: { ...values, p_request_id: key([method, values]) } }
}
export async function assign(request: ScopedRpc, command: ReturnType<typeof assignmentCommand>) {
  const receipt = z
    .object({ status: z.string(), claim_id: id.nullish() })
    .parse(await request(command.method, command.args))
  return receipt.status
}
export type StaffAction =
  | { action: 'cancel'; claim: string; why: string }
  | { action: 'dispatch'; classId: string }
  | { action: 'duplicate' }
  | { action: 'reopen'; why: string; claimDeadline?: string | null }
export async function changeStaffing(request: ScopedRpc, state: Staffing, change: StaffAction, key: Retry) {
  const { info, actor, job, options } = state
  const rights = assignmentRights(info, job, actor)
  if (change.action === 'cancel') {
    if (!info.claims.some((c) => c.id === change.claim && rights.cancel(c))) return denied()
    const args = { p_claim_id: change.claim, p_reason: reason.parse(change.why) }
    const receipt = await request('cancel_job_assignment', { ...args, p_request_id: key(args) })
    if (receipt !== change.claim) throw new Error('conflict')
    return job.id
  }
  const base = { p_job_id: job.id, p_expected_version: info.version }
  if (change.action === 'dispatch') {
    if (
      !rights.dispatch ||
      !options ||
      (change.classId && !options.classes.some((c) => c.id === change.classId))
    )
      return denied()
    await request('save_job_dispatch', { ...base, p_class_id: change.classId || null })
    return job.id
  }
  if (!rights[change.action]) return denied()
  const p_payload: Record<string, string | null> =
    change.action === 'reopen'
      ? {
          reason: reason.parse(change.why),
          ...(change.claimDeadline !== undefined
            ? { claim_deadline: change.claimDeadline === null ? null : instant.parse(change.claimDeadline) }
            : {}),
        }
      : {}
  const args = { ...base, p_action: change.action, p_payload }
  const receipt = id.parse(await request('manage_job_offer', { ...args, p_request_id: key(args) }))
  if ((change.action === 'duplicate') === (receipt === job.id)) throw new Error('conflict')
  return receipt
}
export async function relatedLinks(request: ScopedRpc, job: string, lms: boolean) {
  const result = z
    .object({
      course_id: id.nullable(),
      rooms: z.array(z.object({ id, kind: z.enum(['lecturer_course', 'participant_course']) })),
    })
    .parse(await request('job_related_navigation', { p_job_id: job }))
  return {
    course: result.course_id,
    rooms: result.rooms.filter((r) => lms || r.kind === 'lecturer_course'),
  }
}
