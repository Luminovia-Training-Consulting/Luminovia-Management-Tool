import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { zonedInstantForEdit, zonedInstantForScheduleEdit } from '../../shared/courses/dates'
import type { JsonValue } from '../../shared/generated/rust/json-value'
import { jobEditReceiptSchema, jobEditSnapshotSchema } from '../../shared/jobs/job-edit'
import type { SlotDraft } from './course-planning'
import { getDateTimeFormatter } from './format-cache'
import { readJobLifecycleRaw } from './job-staffing'
import { createScopedSessionRpc } from './order-request'

const uuid = z.uuid()
const instant = z.iso.datetime({ offset: true })
const sessionPair = z.object({ starts_at: instant, ends_at: instant })
const lifecycleEditSchema = z.object({
  version: z.int().positive(),
  capacity: z.int().positive().optional(),
  confirmed_count: z.int().nonnegative().optional(),
  can_edit: z.boolean(),
  can_edit_metadata: z.boolean().optional(),
  can_edit_schedule: z.boolean().optional(),
})

export interface JobDirectEditContext {
  client: SupabaseClient
  session: Session
  signal: AbortSignal
}

export interface JobDirectEditSession extends SlotDraft {
  originalStart?: string
  originalEnd?: string
}

export interface JobDirectEditDraft {
  title: string
  description: string
  deliveryType: 'online' | 'onsite'
  location: string
  claimDeadline: string
  terms: string
  sessions: JobDirectEditSession[]
  reason: string
}

export interface JobDirectEditSnapshot {
  jobId: string
  version: number
  timeZone: string
  status: string
  hasConfirmedClaim: boolean
  isArchived: boolean
  canEditMetadata: boolean
  canEditFull: boolean
  canEditSchedule: boolean
  metadataOnly: boolean
  originalDeadline: string | null
  initial: JobDirectEditDraft
}

export function formatZonedMinute(iso: string, timeZone: string): string {
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return ''
  try {
    const parts = getDateTimeFormatter('en-CA', {
      timeZone,
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
      hourCycle: 'h23',
    }).formatToParts(date)
    const part = (type: string) => parts.find((item) => item.type === type)?.value ?? ''
    const hour = part('hour') === '24' ? '00' : part('hour')
    return `${part('year')}-${part('month')}-${part('day')}T${hour}:${part('minute')}`
  } catch {
    return ''
  }
}

export async function loadJobDirectEditSnapshot(
  ctx: JobDirectEditContext,
  jobId: string,
): Promise<JobDirectEditSnapshot> {
  const validId = uuid.parse(jobId)
  const rpc = createScopedSessionRpc(ctx.client, ctx.session, ctx.signal)
  const [rawSnapshot, rawLifecycle] = await Promise.all([
    rpc('job_direct_edit_snapshot', { p_job_id: validId }),
    readJobLifecycleRaw(rpc, validId, ctx.session.user.id, true).catch(() => null),
  ])
  const snap = jobEditSnapshotSchema.parse(rawSnapshot)
  if (snap.job_id !== validId) throw new Error('target_mismatch')
  const lc = rawLifecycle ? lifecycleEditSchema.safeParse(rawLifecycle).data : undefined
  const f = snap.fields
  const str = (key: string) => (typeof f[key] === 'string' ? f[key] : '')
  const timeZone = str('time_zone') || Intl.DateTimeFormat().resolvedOptions().timeZone
  const status = str('status')
  const deliveryType = str('delivery_type') === 'onsite' ? 'onsite' : 'online'
  const rawDeadline = typeof f.claim_deadline === 'string' ? f.claim_deadline : null
  const parsedSessions = z.array(sessionPair).safeParse(f.sessions).data ?? []
  const hasConfirmedClaim = snap.assignment_id !== null || (lc?.confirmed_count ?? 0) > 0
  const isArchived = status === 'archived'
  const canEditMetadata = !isArchived && (lc?.can_edit_metadata ?? true)
  const canEditFull =
    !isArchived &&
    (hasConfirmedClaim
      ? snap.assignment_id !== null && (lc?.capacity ?? 1) === 1
      : Boolean(lc?.can_edit ?? true))
  const canEditSchedule = !isArchived && canEditFull && (hasConfirmedClaim || lc?.can_edit_schedule !== false)
  const initial: JobDirectEditDraft = {
    title: str('title'),
    description: str('description'),
    deliveryType,
    location: str('location'),
    claimDeadline: rawDeadline ? formatZonedMinute(rawDeadline, timeZone) : '',
    terms: str('terms'),
    sessions: parsedSessions.map((item) => ({
      start: formatZonedMinute(item.starts_at, timeZone),
      end: formatZonedMinute(item.ends_at, timeZone),
      originalStart: item.starts_at,
      originalEnd: item.ends_at,
    })),
    reason: '',
  }
  return {
    jobId: validId,
    version: lc?.version ?? snap.version,
    timeZone,
    status,
    hasConfirmedClaim,
    isArchived,
    canEditMetadata,
    canEditFull,
    canEditSchedule,
    metadataOnly: !canEditFull && canEditMetadata,
    originalDeadline: rawDeadline,
    initial,
  }
}

function resolveSessions(draft: JobDirectEditDraft, zone: string) {
  if (!draft.sessions.length || draft.sessions.length > 60) {
    throw new Error('Bitte mindestens einen und höchstens 60 Termine angeben.')
  }
  const rows = draft.sessions
    .map((slot) => {
      const starts_at = zonedInstantForScheduleEdit(slot.start, zone, slot.originalStart, zone)
      const ends_at = zonedInstantForScheduleEdit(slot.end, zone, slot.originalEnd, zone)
      if (!starts_at || !ends_at) {
        throw new Error('Bitte gültige, eindeutige Zeiten in der Auftragszeitzone eingeben.')
      }
      if (Date.parse(ends_at) <= Date.parse(starts_at)) {
        throw new Error('Das Ende jedes Termins muss nach dem Beginn liegen.')
      }
      return { starts_at, ends_at }
    })
    .sort((a, b) => Date.parse(a.starts_at) - Date.parse(b.starts_at))
  for (let i = 1; i < rows.length; i++) {
    if (Date.parse(rows[i]!.starts_at) < Date.parse(rows[i - 1]!.ends_at)) {
      throw new Error('Termine dürfen sich nicht überschneiden.')
    }
  }
  return rows
}

export async function saveJobDirectEdit(
  ctx: JobDirectEditContext,
  snapshot: JobDirectEditSnapshot,
  draft: JobDirectEditDraft,
  requestId: string,
): Promise<{ changed: boolean }> {
  if (snapshot.isArchived || (!snapshot.canEditFull && !snapshot.canEditMetadata)) {
    throw new Error('Dieser Auftrag kann derzeit nicht bearbeitet werden.')
  }
  const title = draft.title.trim()
  if (!title || title.length > 200) throw new Error('Bitte einen gültigen Titel (1–200 Zeichen) eingeben.')
  if (draft.description.length > 12000) throw new Error('Die Beschreibung darf maximal 12.000 Zeichen haben.')
  const rpc = createScopedSessionRpc(ctx.client, ctx.session, ctx.signal)
  const payload: Record<string, JsonValue> = {}
  if (title !== snapshot.initial.title.trim()) payload.title = title
  if (draft.description !== snapshot.initial.description) payload.description = draft.description

  if (!snapshot.metadataOnly) {
    if (!snapshot.hasConfirmedClaim && draft.deliveryType !== snapshot.initial.deliveryType) {
      payload.delivery_type = draft.deliveryType
    }
    if (draft.location.length > 500) throw new Error('Der Ort darf maximal 500 Zeichen haben.')
    if (draft.location !== snapshot.initial.location) {
      if (
        snapshot.hasConfirmedClaim &&
        draft.deliveryType === 'online' &&
        !/^https:\/\/\S+/i.test(draft.location.trim())
      ) {
        throw new Error('Bei Online-Aufträgen mit Zuweisung muss der Ort eine gültige https-URL sein.')
      }
      payload.location = draft.location
    }
    if (draft.terms.length > 12000) throw new Error('Die Bedingungen dürfen maximal 12.000 Zeichen haben.')
    if (draft.terms !== snapshot.initial.terms) payload.terms = draft.terms
    if (draft.claimDeadline !== snapshot.initial.claimDeadline) {
      const resolved = draft.claimDeadline
        ? zonedInstantForEdit(
            draft.claimDeadline,
            snapshot.timeZone,
            snapshot.initial.claimDeadline,
            snapshot.originalDeadline,
          )
        : null
      if (draft.claimDeadline && !resolved) {
        throw new Error('Bitte eine gültige, eindeutige Annahmefrist eingeben.')
      }
      if (resolved && Date.parse(resolved) <= Date.now()) {
        throw new Error('Die Annahmefrist muss in der Zukunft liegen.')
      }
      payload.claim_deadline = resolved
    }
    if (snapshot.canEditSchedule && draft.sessions.length) {
      const nextSessions = resolveSessions(draft, snapshot.timeZone)
      const prevSessions = resolveSessions(snapshot.initial, snapshot.timeZone)
      const sameSessions =
        nextSessions.length === prevSessions.length &&
        nextSessions.every(
          (item, index) =>
            item.starts_at === prevSessions[index]!.starts_at &&
            item.ends_at === prevSessions[index]!.ends_at,
        )
      if (!sameSessions) payload.sessions = nextSessions
    }
  }

  const changedKeys = Object.keys(payload)
  if (!changedKeys.length) return { changed: false }

  const onlyMetadata = changedKeys.every((key) => key === 'title' || key === 'description')
  if (snapshot.metadataOnly || (!snapshot.hasConfirmedClaim && onlyMetadata)) {
    const result = await rpc('manage_job_offer', {
      p_job_id: snapshot.jobId,
      p_expected_version: snapshot.version,
      p_action: 'edit_metadata',
      p_request_id: uuid.parse(requestId),
      p_payload: payload,
    })
    if (result !== snapshot.jobId) throw new Error('conflict')
    return { changed: true }
  }

  const reason = draft.reason.trim()
  if (snapshot.hasConfirmedClaim && reason.length < 5) {
    throw new Error('Bitte eine Begründung mit mindestens 5 Zeichen eingeben.')
  }
  if (reason.length > 2000) throw new Error('Die Begründung darf maximal 2.000 Zeichen haben.')
  const receipt = jobEditReceiptSchema.parse(
    await rpc('apply_job_direct_edit', {
      p_job_id: snapshot.jobId,
      p_expected_version: snapshot.version,
      p_request_id: uuid.parse(requestId),
      p_payload: payload,
      p_reason: reason.length >= 5 ? reason : null,
    }),
  )
  if (receipt.job_id !== snapshot.jobId || receipt.version < snapshot.version) throw new Error('conflict')
  return { changed: true }
}

export function jobDirectEditErrorMessage(error: unknown): string {
  const code = typeof error === 'object' && error !== null && 'code' in error ? String(error.code) : ''
  if (code === '42501' || code === 'PT403') return 'Keine Berechtigung zum Bearbeiten dieses Auftrags.'
  if (code === '409' || code === '40001' || code === 'PT409') {
    return 'Der Auftrag wurde inzwischen geändert. Bitte neu laden und erneut versuchen.'
  }
  if (code === '22023') return 'Die Eingaben sind für den aktuellen Auftragsstatus nicht zulässig.'
  if (error instanceof Error && /[äöüÄÖÜß\s]/.test(error.message)) return error.message
  return 'Änderungen konnten nicht gespeichert werden. Bitte Eingaben prüfen und erneut versuchen.'
}
