import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { sessionRequest } from './order-request'
import { canReadOrders, ownAllocation, type Allocation } from './orders'
import { windowRows, type Appointment } from './agenda'
import { assertCurrent } from './portal-setup'
import { readJob, type JobDetail } from './jobs'
import { hasTeachingRole } from '../../shared/auth/internal-capabilities'

export type ClaimCheck =
  | {
      state: 'accepted'
      allocation?: Allocation
      jobId?: string
      courseRunId?: string | null
      confirmedAt?: string
    }
  | { state: 'ready' | 'conflict' | 'restricted' | 'closed' }
export type ClaimContext = {
  client: SupabaseClient
  session: Session
  permissions: readonly string[]
  signal: AbortSignal
  roles?: readonly string[]
}

const sessionRolesCache = new WeakMap<Session, readonly string[]>()

const lifecycleClaimsSchema = z.object({
  claims: z.array(z.object({ lecturer_id: z.uuid(), status: z.string(), created_at: z.string().optional() })),
})
const upcomingCaseSchema = z.array(z.object({ job_id: z.uuid() }))
const relatedCourseSchema = z.object({ course_id: z.uuid().nullable() })

function isActorListedOnJob(job: JobDetail, actor: string): boolean {
  const actorLower = actor.toLowerCase()
  const lists = [job.assigned_lecturers, job.confirmed_lecturers]
  return lists.some((list) => list?.some((entry) => entry.id.toLowerCase() === actorLower))
}

async function resolveCourseRunId(ctx: ClaimContext, job: JobDetail): Promise<string | null> {
  if (job.course_run_id !== undefined) return job.course_run_id
  try {
    const raw = await sessionRequest(
      ctx.client,
      ctx.session,
      'job_related_navigation',
      { p_job_id: job.id },
      ctx.signal,
    )
    const parsed = relatedCourseSchema.safeParse(raw)
    return parsed.success ? parsed.data.course_id : null
  } catch (error) {
    if (ctx.signal.aborted) throw error
    return null
  }
}

async function isActorConfirmedFallback(
  ctx: ClaimContext,
  job: JobDetail,
  actor: string,
): Promise<{ accepted: boolean; confirmedAt?: string }> {
  if (isActorListedOnJob(job, actor)) return { accepted: true }
  if (job.confirmed_count <= 0) return { accepted: false }
  const actorLower = actor.toLowerCase()
  const { client, session, permissions, signal } = ctx
  if (permissions.includes('jobs.manage')) {
    try {
      const raw = await sessionRequest(client, session, 'job_lifecycle', { p_job_id: job.id }, signal)
      const parsed = lifecycleClaimsSchema.safeParse(raw)
      if (parsed.success) {
        const match = parsed.data.claims.find(
          (entry) => entry.status === 'confirmed' && entry.lecturer_id.toLowerCase() === actorLower,
        )
        if (match) return { accepted: true, confirmedAt: match.created_at }
      }
    } catch (error) {
      if (signal.aborted) throw error
    }
  }
  try {
    const raw = await sessionRequest(client, session, 'assignment_case_rows', { p_actor: actor }, signal)
    const parsed = upcomingCaseSchema.safeParse(raw)
    if (parsed.success && parsed.data.some((row) => row.job_id.toLowerCase() === job.id.toLowerCase())) {
      return { accepted: true }
    }
  } catch (error) {
    if (signal.aborted) throw error
  }
  return { accepted: false }
}

export function claimConsent(job: JobDetail, actor: string) {
  return JSON.stringify([
    actor,
    job.id,
    job.terms_version,
    job.amount,
    job.total_amount,
    job.currency,
    job.rate_unit,
    job.terms,
    job.company_internal,
    job.dispatch_only,
    job.requires_contract,
    job.delivery_type,
    job.location,
    job.time_zone,
    job.title,
    job.job_sessions,
  ])
}

// Both calendars are walked in start order. Touching endpoints do not conflict.
export function overlaps(job: JobDetail, appointments: Appointment[]) {
  const slots = [...job.job_sessions].sort((a, b) => Date.parse(a.starts_at) - Date.parse(b.starts_at))
  let next = 0
  for (const item of [...appointments].sort((a, b) => Date.parse(a.start) - Date.parse(b.start))) {
    if (item.job === job.id) continue
    if (!item.job || !(Date.parse(item.start) < Date.parse(item.end))) throw new Error('invalid_appointment')
    while (slots[next] && Date.parse(slots[next]!.ends_at) <= Date.parse(item.start)) next++
    if (slots[next] && Date.parse(slots[next]!.starts_at) < Date.parse(item.end)) return true
  }
  return false
}

export async function inspectOffer(ctx: ClaimContext, job: JobDetail): Promise<ClaimCheck> {
  const { client, session, permissions, signal } = ctx
  if (job.dispatch_only) return { state: 'restricted' }
  const actor = session.user.id
  let roles = ctx.roles ?? sessionRolesCache.get(session)
  if (!roles) {
    roles = z
      .array(z.string())
      .parse(
        await sessionRequest(
          client,
          session,
          'session_directory',
          { p_lookup: 'roles', user: actor },
          signal,
        ),
      )
    sessionRolesCache.set(session, roles)
  }
  if (!canReadOrders(roles, permissions)) return { state: 'restricted' }
  const isLecturer = hasTeachingRole(roles)
  if (isActorListedOnJob(job, actor)) {
    const courseRunId = await resolveCourseRunId(ctx, job)
    return {
      state: 'accepted',
      jobId: job.id,
      courseRunId,
    }
  }
  if (!isLecturer) return { state: 'restricted' }
  const allocation = await ownAllocation(client, session, job.id, signal)
  if (allocation) {
    const courseRunId = await resolveCourseRunId(ctx, job)
    return {
      state: 'accepted',
      allocation,
      jobId: job.id,
      courseRunId,
      confirmedAt: allocation.created_at,
    }
  }
  const fallback = await isActorConfirmedFallback(ctx, job, actor)
  if (fallback.accepted) {
    const courseRunId = await resolveCourseRunId(ctx, job)
    return {
      state: 'accepted',
      jobId: job.id,
      courseRunId,
      confirmedAt: fallback.confirmedAt,
    }
  }
  if (
    job.status !== 'published' ||
    !job.open_positions ||
    !job.terms_version ||
    (!job.company_internal && (job.amount == null || job.total_amount === null)) ||
    !job.job_sessions.length ||
    (job.claim_deadline && Date.parse(job.claim_deadline) <= Date.now())
  )
    return { state: 'closed' }
  const from = new Date(Math.min(...job.job_sessions.map((slot) => Date.parse(slot.starts_at))))
  const to = new Date(Math.max(...job.job_sessions.map((slot) => Date.parse(slot.ends_at))))
  // Both projections are actor-scoped and independent once the exact allocation is absent.
  const [blockData, assigned] = await Promise.all([
    sessionRequest(client, session, 'training_block_review', { p_job_id: job.id }, signal),
    windowRows(client, actor, 'assignments', from, to, signal),
  ])
  await assertCurrent(client, session)
  const block = z
    .object({ job_id: z.literal(job.id), provisional: z.boolean(), eligibility: z.string() })
    .nullable()
    .parse(blockData)
  if (block && (block.provisional || block.eligibility !== 'self_claim')) return { state: 'restricted' }
  signal.throwIfAborted()
  return { state: overlaps(job, assigned) ? 'conflict' : 'ready' }
}

export const claimMessages = {
  confirmed: 'Auftrag bestätigt.',
  already_assigned: 'Dieser Auftrag wurde bereits angenommen.',
  conflict: 'Ein anderer Termin überschneidet sich mit diesem Auftrag.',
  terms_changed: 'Die Bedingungen wurden geändert. Bitte prüfe das Angebot erneut.',
  not_eligible: 'Die Voraussetzungen für die Annahme sind nicht erfüllt.',
  prerequisite_missing: 'Für die Annahme fehlen erforderliche Nachweise.',
  filled: 'Alle Plätze sind bereits vergeben.',
  unavailable: 'Dieses Angebot ist nicht mehr verfügbar.',
  idempotency_conflict: 'Bitte lade das Angebot neu und prüfe den Auftragsstatus.',
  quote_unavailable: 'Das Honorar konnte nicht bestätigt werden.',
}
export async function acceptOffer(ctx: ClaimContext, job: JobDetail, consent: string, key: string) {
  const { client, session, signal } = ctx
  if (consent !== claimConsent(job, session.user.id)) throw new Error('offer_changed')
  const latest = await readJob(client, session, job.id, signal, true)
  if (claimConsent(latest, session.user.id) !== consent) return 'terms_changed'
  const review = await inspectOffer(ctx, latest)
  if (review.state === 'accepted') return 'already_assigned'
  if (review.state !== 'ready') return review.state === 'conflict' ? 'conflict' : 'unavailable'
  if (job.terms_version === undefined) return 'unavailable'
  const result = z.object({ status: z.enum(claimMessagesKeys), claim_id: z.uuid().optional() }).parse(
    await sessionRequest(
      client,
      session,
      'claim_job',
      {
        p_job_id: job.id,
        p_terms_version: job.terms_version,
        p_idempotency_key: z.uuid().parse(key),
      },
      signal,
    ),
  )
  if (result.status === 'confirmed' && !result.claim_id) throw new Error('claim_receipt')
  return result.status
}

const claimMessagesKeys = Object.keys(claimMessages) as (keyof typeof claimMessages)[]
