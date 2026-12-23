import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { assertCurrent } from './portal-setup'
import { cachedRead } from './query-cache'

export const deletableKinds = [
  'account',
  'announcement',
  'assignment',
  'availability',
  'building_block',
  'chat_room',
  'contract',
  'course_review',
  'course_run',
  'course_session',
  'course_template',
  'document',
  'forum_post',
  'forum_thread',
  'global_event',
  'invoice',
  'job',
  'message',
  'organisation',
  'organisation_contact',
  'personal_event',
  'resource_comment',
  'saved_job_view',
  'topic',
  'wiki_page',
] as const

export const deletableKindSchema = z.enum(deletableKinds)
export const deletableKindLabels: Record<DeletableKind, string> = {
  account: 'Konto',
  announcement: 'Ankündigung',
  assignment: 'Einsatz',
  availability: 'Verfügbarkeit',
  building_block: 'Baustein',
  chat_room: 'Chatraum',
  contract: 'Vertrag',
  course_review: 'Kursbewertung',
  course_run: 'Kursdurchführung',
  course_session: 'Unterrichtstermin',
  course_template: 'Kursvorlage',
  document: 'Dokument',
  forum_post: 'Forenbeitrag',
  forum_thread: 'Forendiskussion',
  global_event: 'Globaler Termin',
  invoice: 'Rechnung',
  job: 'Auftrag',
  message: 'Nachricht',
  organisation: 'Unternehmen',
  organisation_contact: 'Ansprechperson',
  personal_event: 'Persönlicher Termin',
  resource_comment: 'Kommentar',
  saved_job_view: 'Gespeicherte Ansicht',
  topic: 'Thema',
  wiki_page: 'Wikiseite',
}

export function isDeletableKind(kind: string): kind is DeletableKind {
  return deletableKindSchema.safeParse(kind).success
}

const idSchema = z.uuid()
const countSchema = z.int().nonnegative()
const accessSchema = z.object({ can_admin: z.boolean(), kinds: z.array(z.string()) })
const receiptSchema = z.object({
  operation_id: idSchema,
  kind: z.string(),
  id: idSchema,
  status: z.enum(['pending', 'failed', 'completed']),
})
const planSchema = z.object({
  plan_id: idSchema,
  id: idSchema,
  kind: deletableKindSchema,
  label: z.string(),
  expires_at: z.iso.datetime({ offset: true }),
  can_confirm: z.boolean(),
  blockers: z.array(z.object({ kind: z.string(), count: countSchema })),
  counts: z.record(z.string(), countSchema),
})

export type DeletableKind = z.infer<typeof deletableKindSchema>
export type DeletionContext = { client: SupabaseClient; session: Session; signal: AbortSignal }
export type DeletionAccess = { can_admin: boolean; kinds: string[] }
export type DeletionPlan = {
  plan_id: string
  id: string
  kind: DeletableKind
  label: string
  expires_at: string
  can_confirm: boolean
  blockers: { kind: string; count: number }[]
  counts: Record<string, number>
}
export type DeletionReceipt = {
  operation_id: string
  kind: string
  id: string
  status: 'pending' | 'failed' | 'completed'
}
export type DeletionAttempt = { target: string; plan_id: string; request_id: string }

function parsePlan(data: unknown, expectedKind: DeletableKind, targetId: string): DeletionPlan {
  const parsed = planSchema.parse(data)
  if (parsed.kind !== expectedKind || parsed.id !== targetId) throw new Error('target_mismatch')
  return parsed
}

function parseReceipt(
  expectedKind: DeletableKind,
  data: unknown,
  targetId: string,
  operationId?: string,
): DeletionReceipt {
  const parsed = receiptSchema.parse(data)
  if (
    parsed.kind !== expectedKind ||
    parsed.id !== targetId ||
    (operationId && parsed.operation_id !== operationId)
  ) {
    throw new Error('receipt_mismatch')
  }
  return parsed
}

async function request(
  { client, session, signal }: DeletionContext,
  path: string,
  body?: Record<string, string>,
) {
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const { data, error } = await client.functions.invoke('accounts/v1/deletions/' + path, {
    method: body ? 'POST' : 'GET',
    body,
    signal,
    headers: { Authorization: 'Bearer ' + session.access_token },
  })
  signal.throwIfAborted()
  if (error) throw error
  await assertCurrent(client, session)
  signal.throwIfAborted()
  return data
}

export async function deletionAccess(ctx: DeletionContext): Promise<DeletionAccess> {
  return cachedRead(
    {
      userId: ctx.session.user.id,
      key: 'deletion:access',
      ttlMs: 60_000,
      signal: ctx.signal,
    },
    async (sharedSignal) => accessSchema.parse(await request({ ...ctx, signal: sharedSignal }, 'access')),
  )
}

export async function previewEntityDeletion(
  ctx: DeletionContext,
  kind: DeletableKind,
  targetId: string,
): Promise<DeletionPlan> {
  const validKind = deletableKindSchema.parse(kind)
  const validId = idSchema.parse(targetId)
  const data = await request(ctx, 'preview', { kind: validKind, id: validId })
  return parsePlan(data, validKind, validId)
}

export function buildDeletionAttempt(
  plan: DeletionPlan,
  targetId: string,
  acknowledged: boolean,
  confirmationText: string,
): DeletionAttempt {
  const validTarget = idSchema.parse(targetId)
  const checked = parsePlan(plan, plan.kind, validTarget)
  if (!checked.can_confirm || checked.blockers.length > 0 || !acknowledged) {
    throw new Error('confirmation_required')
  }
  if (confirmationText.trim() !== 'DELETE') {
    throw new Error('confirmation_required')
  }
  if (Date.parse(checked.expires_at) <= Date.now()) {
    throw new Error('review_expired')
  }
  return { target: validTarget, plan_id: checked.plan_id, request_id: crypto.randomUUID() }
}

// Reusing the exact plan and request ID is the only safe retry after a lost response.
export async function confirmEntityDeletion(
  ctx: DeletionContext,
  kind: DeletableKind,
  attempt: DeletionAttempt,
): Promise<DeletionReceipt> {
  const validKind = deletableKindSchema.parse(kind)
  const validTarget = idSchema.parse(attempt.target)
  const data = await request(ctx, 'confirm', {
    plan_id: idSchema.parse(attempt.plan_id),
    request_id: idSchema.parse(attempt.request_id),
    confirmation: 'DELETE',
  })
  return parseReceipt(validKind, data, validTarget)
}

export async function resumeEntityDeletion(
  ctx: DeletionContext,
  kind: DeletableKind,
  receipt: DeletionReceipt,
): Promise<DeletionReceipt> {
  const validKind = deletableKindSchema.parse(kind)
  const current = parseReceipt(validKind, receipt, receipt.id)
  if (current.status === 'completed') throw new Error('already_completed')
  const data = await request(ctx, 'operations/' + current.operation_id, {})
  return parseReceipt(validKind, data, current.id, current.operation_id)
}

export function deletionFailure(error: unknown): 'session' | 'denied' | 'changed' | 'unavailable' {
  const code = error instanceof Error ? error.message : ''
  const status = (error as { context?: { status?: number } } | null)?.context?.status
  if (status === 401 || code === 'session_changed') return 'session'
  if (status === 403 || code === 'denied' || (error as { code?: string } | null)?.code === '42501') {
    return 'denied'
  }
  if (status === 409 || status === 400 || code === 'review_expired') return 'changed'
  return 'unavailable'
}
