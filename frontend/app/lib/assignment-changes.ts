import type { JsonValue } from '../../shared/generated/rust'
import { z } from 'zod'
import {
  assignmentChangeSchema,
  assignmentChangeCasePageSchema,
  candidateSchema,
  type AssignmentChange,
  type ChangeCandidate,
  type AssignmentChangeCaseCursor,
  type AssignmentChangeAction,
  type AssignmentSnapshot,
} from '../../shared/changes/schema'
import { zonedInstantForScheduleEdit, validScheduleIntervals } from '../../shared/courses/dates'
import { parseIsoOffsetEpochMs, validZone } from '../../shared/courses/instants'
import { getDateTimeFormatter } from './format-cache'
import type { ScopedRpc } from './scoped-rpc'
import type { SlotDraft } from './course-planning'
export type { AssignmentChange, ChangeCandidate, AssignmentChangeCaseCursor, AssignmentSnapshot }
const uuid = z.uuid()
export const changeStatus = {
  draft: 'Entwurf',
  submitted: 'Eingereicht',
  awaiting_response: 'Antwort offen',
  accepted: 'Zugestimmt',
  applied: 'Übernommen',
  withdrawn: 'Zurückgezogen',
  rejected: 'Abgelehnt',
}
export const rateLabels = {
  fixed_total: 'Pauschal',
  per_day: 'Pro Tag',
  per_hour: 'Pro Stunde',
  per_teaching_unit: 'Pro Unterrichtseinheit',
}
export const decisionLabels = {
  submit: 'Einreichen',
  coordinate: 'Abstimmung bestätigen',
  accept: 'Zustimmen',
  reject: 'Ablehnen',
  withdraw: 'Zurückziehen',
  apply: 'Übernehmen',
  apply_direct_correction: 'Korrektur direkt anwenden',
  approve: 'Änderung genehmigen',
}
export type Decision = AssignmentChangeAction | 'approve'
export type ChangeScope = { job: string | null; claim: string | null }
export function changeScope(job: unknown, claim: unknown): ChangeScope | null {
  if (
    (job !== undefined && !uuid.safeParse(job).success) ||
    (claim !== undefined && !uuid.safeParse(claim).success)
  )
    return null
  return { job: typeof job === 'string' ? job : null, claim: typeof claim === 'string' ? claim : null }
}
function validScope(scope: ChangeScope) {
  if (scope.job !== null) uuid.parse(scope.job)
  if (scope.claim !== null) uuid.parse(scope.claim)
}
export async function fetchCases(
  rpc: ScopedRpc,
  scope: ChangeScope,
  history: boolean,
  cursor?: AssignmentChangeCaseCursor,
) {
  validScope(scope)
  const page = assignmentChangeCasePageSchema.parse(
    await rpc('assignment_change_cases_page', {
      p_history: history,
      p_job_id: scope.job ?? null,
      p_claim_id: scope.claim ?? null,
      p_after_at: cursor?.at ?? null,
      p_after_id: cursor?.id ?? null,
    }),
  )
  if (
    page.items.some(
      (item) =>
        (scope.job && item.original.job_id !== scope.job) || (scope.claim && item.claim_id !== scope.claim),
    )
  )
    throw new Error('denied')
  if (page.next_cursor && (!page.items.length || page.next_cursor.id === cursor?.id))
    throw new Error('invalid_cursor')
  return page
}
export async function fetchChange(rpc: ScopedRpc, id: string) {
  const rows = z
    .array(assignmentChangeSchema)
    .length(1)
    .parse(await rpc('assignment_changes', { p_id: uuid.parse(id) }))
  const item = rows[0]!
  if (
    item.id !== id ||
    item.original.claim_id !== item.claim_id ||
    item.proposed.claim_id !== item.claim_id ||
    item.original.job_id !== item.proposed.job_id
  )
    throw new Error('denied')
  return item
}
export async function fetchCandidates(rpc: ScopedRpc, scope: ChangeScope) {
  validScope(scope)
  const data =
    scope.job || scope.claim
      ? await rpc('changeable_assignments_for_link', { p_job_id: scope.job, p_claim_id: scope.claim })
      : await rpc('changeable_assignments', {})
  const rows = z.array(candidateSchema).parse(data)
  if (
    rows.some(
      (row) =>
        row.current.claim_id !== row.claim_id ||
        (scope.claim && row.claim_id !== scope.claim) ||
        (scope.job && row.current.job_id !== scope.job),
    )
  )
    throw new Error('denied')
  return rows.filter((row) => !row.customer_view)
}
export function allowedDecisions(row: AssignmentChange): Decision[] {
  const actions: Decision[] = []
  if (row.review_mode === 'management') {
    if (row.can_review && row.status === 'submitted') {
      if (row.can_approve) actions.push('approve')
      actions.push('reject')
    }
    return actions
  }
  if (row.customer_view) return actions
  if (row.can_submit && !row.direct_fee_correction && !row.direct_schedule_correction) actions.push('submit')
  if (row.can_coordinate) actions.push('coordinate')
  if (row.can_respond && !row.awaits_location_disclosure) actions.push('accept')
  if (row.can_respond || row.can_coordinate) actions.push('reject')
  if (row.can_withdraw) actions.push('withdraw')
  if (row.can_apply) actions.push('apply')
  if (row.can_apply_direct_correction && !row.requested_by_customer) actions.push('apply_direct_correction')
  return actions
}
export function requiresNote(action: Decision) {
  return ['reject', 'withdraw', 'apply_direct_correction'].includes(action)
}
export function requiresReview(item: AssignmentChange, action: Decision) {
  return (
    ['accept', 'coordinate', 'approve', 'apply', 'apply_direct_correction'].includes(action) ||
    (action === 'submit' && !!item.retire_session_id)
  )
}
export function decisionReady(item: AssignmentChange, action: Decision, note: string, accepted: boolean) {
  const text = note.trim()
  return (
    allowedDecisions(item).includes(action) &&
    !text.includes('\0') &&
    Array.from(text).length <= 2000 &&
    (!requiresNote(action) || Array.from(text).length >= 5) &&
    (!requiresReview(item, action) || accepted)
  )
}
export async function decideChange(
  rpc: ScopedRpc,
  item: AssignmentChange,
  action: Decision,
  note: string,
  accepted: boolean,
  key: string,
) {
  if (!decisionReady(item, action, note, accepted)) throw new Error('denied')
  const rpcName =
    item.review_mode === 'management' ? 'decide_company_assignment_change' : 'assignment_change_action'
  const receipt = uuid.parse(
    await rpc(rpcName, {
      p_id: item.id,
      p_action: action,
      p_expected_version: item.version,
      p_note: note.trim(),
      p_request_id: uuid.parse(key),
    }),
  )
  if (receipt !== item.id) throw new Error('unexpected_receipt')
  return receipt
}
const at = z.iso.datetime({ offset: true })
const withdrawals = z.object({
  items: z
    .array(
      z.object({
        id: uuid,
        claim_id: uuid,
        job_id: uuid,
        job_title: z.string(),
        lecturer_name: z.string(),
        status: z.enum(['pending', 'approved', 'rejected', 'withdrawn', 'superseded']),
        created_at: at,
        resolved_at: at.nullable(),
        can_review: z.boolean(),
      }),
    )
    .max(200),
  next_cursor: z.object({ id: uuid, at }).nullable(),
})
export const releaseStatus = {
  pending: 'Offen',
  approved: 'Genehmigt',
  rejected: 'Abgelehnt',
  withdrawn: 'Zurückgezogen',
  superseded: 'Ersetzt',
}
export async function fetchWithdrawals(
  rpc: ScopedRpc,
  history: boolean,
  cursor?: AssignmentChangeCaseCursor,
) {
  const page = withdrawals.parse(
    await rpc('assignment_withdrawal_cases', {
      p_history: history,
      p_after_at: cursor?.at ?? null,
      p_after_id: cursor?.id ?? null,
    }),
  )
  if (page.next_cursor && (!page.items.length || page.next_cursor.id === cursor?.id))
    throw new Error('invalid_cursor')
  return page
}

export type Original = ChangeCandidate | AssignmentChange
export type ChangeMode = 'general' | 'fee' | 'correction' | 'retire'
export function proposed(row: Original) {
  return 'proposed' in row ? row.proposed : row.current
}
export function changeRights(row: Original, manage: boolean) {
  const edit = 'proposed' in row
  const active = !row.customer_view && (!edit || (row.can_edit && row.review_mode !== 'management'))
  const shared = !!row.shared_schedule_only
  const commercial = active && edit && (!shared || !!row.shared_commercial_editable)
  const linked = !!proposed(row).course_run_id
  return {
    active,
    shared,
    commercial,
    price: commercial && row.can_price,
    location: active && !shared && !proposed(row).location_hidden,
    schedule: active && (edit || (linked && manage)) && (!linked || !!row.schedule_editable),
    retire: active && (edit || manage) && !!row.retirement_candidates?.length,
    fee: active && (edit || manage) && !!row.can_direct_fee_correct,
    correction: active && (edit || manage) && !!row.can_direct_schedule_correct,
  }
}
export function editingMode(row: Original): ChangeMode {
  if (!('proposed' in row)) return 'general'
  return row.direct_fee_correction
    ? 'fee'
    : row.direct_schedule_correction
      ? 'correction'
      : row.retire_session_id
        ? 'retire'
        : 'general'
}
export function createForm(row: Original) {
  const source = proposed(row)
  const edit = 'proposed' in row
  const mode = editingMode(row)
  const local = (instant: string) => {
    const ms =
      parseIsoOffsetEpochMs(instant) ??
      (/[zZ]|[+-]\d{2}:\d{2}$/.test(instant) ? Number.NaN : Date.parse(instant))
    if (!Number.isFinite(ms) || !validZone(source.time_zone)) return ''
    const parts = getDateTimeFormatter('en-US', {
      timeZone: source.time_zone,
      hourCycle: 'h23',
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
    }).formatToParts(ms)
    let year = ''
    let month = ''
    let day = ''
    let hour = ''
    let minute = ''
    for (const part of parts) {
      if (part.type === 'year') year = part.value
      else if (part.type === 'month') month = part.value
      else if (part.type === 'day') day = part.value
      else if (part.type === 'hour') hour = part.value
      else if (part.type === 'minute') minute = part.value
    }
    return `${year}-${month}-${day}T${hour === '24' ? '00' : hour}:${minute}`
  }
  const slots: SlotDraft[] = source.sessions.map((session, i) => ({
    original: { id: String(i), ...session },
    start: local(session.starts_at),
    end: local(session.ends_at),
  }))
  return {
    mode,
    reason: edit ? row.reason : '',
    location: source.location,
    scope: source.scope,
    cancel: source.cancel,
    terms: source.terms ?? '',
    amount: source.amount?.toString() ?? '',
    total: source.total_amount?.toString() ?? '',
    unit: source.rate_unit ?? 'fixed_total',
    retire: edit ? (row.retire_session_id ?? '') : '',
    slots,
  }
}
export type ChangeForm = ReturnType<typeof createForm>
export function changeIssue(row: Original, form: ChangeForm, manage: boolean) {
  try {
    changePayload(row, form, manage)
    return ''
  } catch (err) {
    switch (err instanceof Error ? err.message : '') {
      case 'money':
        return 'Gib einen positiven Betrag oder null mit höchstens zwei Nachkommastellen ein.'
      case 'schedule':
        return 'Prüfe die Terminreihenfolge, Überschneidungen und die Ortszeiten bei Zeitumstellungen.'
      case 'started':
        return 'Bereits begonnene Termine müssen unverändert bleiben.'
      case 'retire':
        return 'Wähle die freigegebene Unterrichtseinheit aus.'
      case 'scope':
        return 'Prüfe die Länge von Leistungsumfang und Konditionen.'
      case 'location':
        return 'Gib einen gültigen Ort oder einen HTTPS-Link ohne Zugangsdaten ein.'
      case 'reason':
        return 'Die Begründung muss zwischen 5 und 2.000 Zeichen lang sein.'
      default:
        return 'Für diese Änderung fehlt die Freigabe. Bitte lade den aktuellen Stand.'
    }
  }
}
function money(text: string) {
  if (!/^\d{1,10}(?:[.,]\d{1,2})?$/.test(text)) throw new Error('money')
  return Number(text.replace(',', '.'))
}
function proposalSlots(form: ChangeForm, source: AssignmentSnapshot, protectStarted: boolean) {
  if (!form.slots.length || form.slots.length > 60) throw new Error('schedule')
  const zone = source.time_zone
  const times = form.slots.map((slot) => {
    const original = slot.original ? source.sessions[Number(slot.original.id)] : undefined
    const starts_at = zonedInstantForScheduleEdit(slot.start, zone, original?.starts_at, zone)
    const ends_at = zonedInstantForScheduleEdit(slot.end, zone, original?.ends_at, zone)
    if (!starts_at || !ends_at) throw new Error('schedule')
    return { starts_at, ends_at }
  })
  if (!validScheduleIntervals(times)) throw new Error('schedule')
  if (
    protectStarted &&
    source.sessions.some(
      (old) =>
        Date.parse(old.starts_at) <= Date.now() &&
        !times.some((item) => item.starts_at === old.starts_at && item.ends_at === old.ends_at),
    )
  )
    throw new Error('started')
  return times
}
export function changePayload(row: Original, form: ChangeForm, manage: boolean) {
  const rights = changeRights(row, manage)
  const source = proposed(row)
  const reason = form.reason.trim()
  if (!rights.active || ('proposed' in row && editingMode(row) !== form.mode)) throw new Error('denied')
  if (reason.includes('\0') || Array.from(reason).length < 5 || Array.from(reason).length > 2000)
    throw new Error('reason')
  if (form.mode === 'retire') {
    if (!rights.retire || !row.retirement_candidates?.some((v) => v.session_id === form.retire))
      throw new Error('retire')
    return { reason, changes: { retire_session_id: form.retire } }
  }
  if (form.mode === 'fee') {
    if (!rights.fee || !Object.hasOwn(rateLabels, form.unit)) throw new Error('denied')
    const total_amount = money(form.total),
      amount = form.unit === 'fixed_total' ? total_amount : money(form.amount)
    const prior = 'original' in row ? row.original : source
    return {
      reason,
      changes: {
        direct_fee_correction: true,
        amount,
        total_amount,
        ...(form.unit === prior.rate_unit ? {} : { rate_unit: form.unit }),
      },
    }
  }
  if (form.mode === 'correction') {
    if (!rights.correction) throw new Error('denied')
    return {
      reason,
      changes: { direct_schedule_correction: true, sessions: proposalSlots(form, source, true) },
    }
  }
  if (form.mode !== 'general') throw new Error('denied')
  const changes: { [key: string]: JsonValue } = {}
  if (!rights.shared) {
    if (form.scope.length > 12000 || form.scope.includes('\0')) throw new Error('scope')
    changes.scope = form.scope
    changes.cancel = form.cancel
  }
  if (rights.location) {
    if (form.location.length > 500 || form.location.includes('\0')) throw new Error('location')
    if (form.location !== source.location && source.delivery_type === 'online') {
      if (!URL.canParse(form.location)) throw new Error('location')
      const url = new URL(form.location)
      if (url.protocol !== 'https:' || url.username || url.password) throw new Error('location')
    }
    changes.location = form.location
  }
  if (rights.schedule && (rights.shared || !form.cancel))
    changes.sessions = proposalSlots(form, source, rights.shared)
  if (rights.commercial) {
    if (form.terms.length > 12000 || form.terms.includes('\0')) throw new Error('scope')
    changes.terms = form.terms.trim()
  }
  if (rights.price) {
    changes.amount = money(form.amount)
    changes.total_amount = money(form.total)
    if (!rights.shared) {
      if (!Object.hasOwn(rateLabels, form.unit)) throw new Error('money')
      changes.rate_unit = form.unit
    }
  }
  if (!Object.keys(changes).length) throw new Error('denied')
  return { reason, changes }
}
export async function saveChange(
  rpc: ScopedRpc,
  row: Original,
  form: ChangeForm,
  manage: boolean,
  key: string,
) {
  const edit = 'proposed' in row
  const id = uuid.parse(
    await rpc('save_assignment_change', {
      p_id: edit ? row.id : null,
      p_claim_id: row.claim_id,
      p_payload: changePayload(row, form, manage),
      p_expected_version: edit ? row.version : 0,
      p_request_id: uuid.parse(key),
    }),
  )
  if (edit && id !== row.id) throw new Error('unexpected_receipt')
  return id
}
