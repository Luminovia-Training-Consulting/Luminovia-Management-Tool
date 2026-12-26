import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { assertCurrent } from './portal-setup'
import { sessionRequest } from './order-request'
import { fetchPortalQuery, invalidateDomainQueries } from './query-client'
import { safeRandomUuid } from './random-uuid'
import { formatErrorWithRequestId, normalizeRequestId, recordErrorRequestId } from './request-correlation'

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

export const deletableKindTitles: Record<DeletableKind, string> = {
  account: 'Account endgültig löschen',
  announcement: 'Ankündigung endgültig löschen',
  assignment: 'Einsatz endgültig löschen',
  availability: 'Verfügbarkeit endgültig löschen',
  building_block: 'Baustein endgültig löschen',
  chat_room: 'Chatraum endgültig löschen',
  contract: 'Vertrag endgültig löschen',
  course_review: 'Kursbewertung endgültig löschen',
  course_run: 'Durchführung endgültig löschen',
  course_session: 'Unterrichtstermin endgültig löschen',
  course_template: 'Kursvorlage endgültig löschen',
  document: 'Dokument endgültig löschen',
  forum_post: 'Forenbeitrag endgültig löschen',
  forum_thread: 'Forendiskussion endgültig löschen',
  global_event: 'Globalen Termin endgültig löschen',
  invoice: 'Rechnung endgültig löschen',
  job: 'Auftrag endgültig löschen',
  message: 'Nachricht endgültig löschen',
  organisation: 'Unternehmen endgültig löschen',
  organisation_contact: 'Ansprechperson endgültig löschen',
  personal_event: 'Persönlichen Termin endgültig löschen',
  resource_comment: 'Kommentar endgültig löschen',
  saved_job_view: 'Gespeicherte Ansicht endgültig löschen',
  topic: 'Thema endgültig löschen',
  wiki_page: 'Wikiseite endgültig löschen',
}

export function isDeletableKind(kind: string): kind is DeletableKind {
  return deletableKindSchema.safeParse(kind).success
}

const idSchema = z.uuid()
const countSchema = z.int().nonnegative()
export const deletionIdSchema = idSchema
export const deletionCountSchema = countSchema
export const contactReplacementSchema = z.object({
  id: idSchema,
  name: z.string(),
})
export const contactReassignmentSchema = z.object({
  course_count: countSchema,
  company_default_count: countSchema,
  has_more: z.boolean(),
  replacements: z.array(contactReplacementSchema),
})
export const contactChoicesResponseSchema = z.object({
  items: z.array(contactReplacementSchema),
  next_cursor: idSchema.nullable(),
})
export const contactReassignmentResultSchema = z.object({
  course_count: countSchema,
  company_default_count: countSchema,
})
export const deletionAccessSchema = z.object({ can_admin: z.boolean(), kinds: z.array(z.string()) })
export const deletionReceiptSchema = z.object({
  operation_id: idSchema,
  kind: z.string(),
  id: idSchema,
  status: z.enum(['pending', 'failed', 'completed']),
})
export const deletionPlanBaseSchema = z.object({
  plan_id: idSchema,
  id: idSchema,
  kind: z.string(),
  label: z.string(),
  expires_at: z.iso.datetime({ offset: true }),
  can_confirm: z.boolean(),
  blockers: z.array(z.object({ kind: z.string(), count: countSchema })),
  counts: z.record(z.string(), countSchema),
  contact_reassignment: contactReassignmentSchema.optional(),
})
const planSchema = deletionPlanBaseSchema.extend({
  kind: deletableKindSchema,
})

export const deletableKindPluralLabels: Record<string, string> = {
  account: 'Konten',
  announcement: 'Ankündigungen',
  assignment: 'Einsätze',
  availability: 'Verfügbarkeiten',
  building_block: 'Bausteine',
  chat_room: 'Chaträume',
  contract: 'Verträge',
  course_review: 'Kursbewertungen',
  course_run: 'Kursdurchführungen',
  course_session: 'Unterrichtstermine',
  course_template: 'Kursvorlagen',
  document: 'Dateien',
  forum_post: 'Beiträge',
  forum_thread: 'Diskussionen',
  global_event: 'Globale Termine',
  invoice: 'Rechnungen',
  job: 'Aufträge',
  message: 'Nachrichten',
  organisation: 'Unternehmen',
  organisation_contact: 'Ansprechpersonen',
  payment: 'Zahlungen',
  personal_event: 'Persönliche Termine',
  resource_comment: 'Kommentare',
  saved_job_view: 'Gespeicherte Ansichten',
  topic: 'Themen',
  wiki_page: 'Wikiseiten',
}

const dependencyTableLabels: Record<string, string> = {
  'public.course_templates': 'Kursvorlagen',
  'public.course_template_topics': 'Vorlagenthemen',
  'private.course_template_planning_budgets': 'Planungsbudgets',
  'public.course_runs': 'Kursdurchführungen',
  'public.course_sessions': 'Unterrichtstermine',
  'public.jobs': 'Aufträge',
  'public.job_sessions': 'Auftragstermine',
  'public.job_claims': 'Einsätze / Zusagen',
  'public.assignment_sessions': 'Einsatztermine',
  'public.claim_events': 'Zuweisungsverlauf',
  'public.organisations': 'Unternehmen',
  'public.organisation_contacts': 'Ansprechpersonen',
  'public.organisation_memberships': 'Unternehmensmitgliedschaften',
  'public.documents': 'Dateien',
  'public.document_versions': 'Dateiversionen',
  'public.invoices': 'Rechnungen',
  'public.invoice_items': 'Rechnungspositionen',
  'public.payments': 'Zahlungen',
  'public.payment_records': 'Zahlungen',
  'public.contracts': 'Verträge',
  'public.chat_rooms': 'Chaträume',
  'public.chat_members': 'Chatmitglieder',
  'public.chat_messages': 'Nachrichten',
  'public.messages': 'Nachrichten',
  'public.forum_threads': 'Forendiskussionen',
  'public.forum_posts': 'Forenbeiträge',
  'public.wiki_pages': 'Wikiseiten',
  'public.announcements': 'Ankündigungen',
  'public.course_reviews': 'Kursbewertungen',
  'public.course_enrolments': 'Einschreibungen',
  'public.notifications': 'Benachrichtigungen',
  'public.support_tickets': 'Supportanfragen',
  'private.support_tickets': 'Supportanfragen',
  'public.website_enquiries': 'Webseitenanfragen',
  'private.website_enquiries': 'Webseitenanfragen',
  'public.topics': 'Themen',
  'public.profiles': 'Konten',
  'public.global_events': 'Globale Termine',
  'public.personal_events': 'Persönliche Termine',
  'public.resource_comments': 'Kommentare',
  'private.training_venues': 'Standorte',
  'private.course_workspace_settings': 'Kurseinstellungen',
  'private.company_dispatch_settings': 'Versandeinstellungen',
  'private.course_resources': 'Kursmaterialien',
  'private.course_resource_acknowledgements': 'Materialbestätigungen',
  'private.course_attendance': 'Anwesenheitslisten',
  'private.course_teaching_outlines': 'Unterrichtsplanungen',
  'private.course_access_preparation': 'Zugangsvorbereitungen',
  'private.course_material_metadata_revisions': 'Materialversionen',
  'private.course_run_job_requests': 'Auftragsanfragen',
  'private.claim_revenue_ledger': 'Honorar- und Umsatzbuchungen',
  'private.company_lecturer_decisions': 'Dozentenentscheidungen',
  'private.job_dispatch': 'Dispositionsdaten',
  'private.course_weighted_policies': 'Bewertungsschemata',
  'private.wiki_revision_course_templates': 'Wiki-Verknüpfungen',
}

/** Convert backend schema-qualified table names or blocker codes into readable German labels. */
export function humanizeDeletionDependency(raw: string): string {
  if (Object.hasOwn(dependencyTableLabels, raw)) return dependencyTableLabels[raw]!
  if (Object.hasOwn(deletableKindPluralLabels, raw)) return deletableKindPluralLabels[raw]!
  const bare = raw.replace(/^(?:public|private|auth|storage)\./, '')
  if (Object.hasOwn(deletableKindPluralLabels, bare)) return deletableKindPluralLabels[bare]!
  return bare
    .split('_')
    .filter(Boolean)
    .map((part) => part.charAt(0).toUpperCase() + part.slice(1))
    .join(' ')
}

export type DeletableKind = z.infer<typeof deletableKindSchema>
export type ContactReplacement = z.infer<typeof contactReplacementSchema>
export type ContactReassignment = z.infer<typeof contactReassignmentSchema>
export type ContactChoicesResponse = z.infer<typeof contactChoicesResponseSchema>
export type ContactReassignmentResult = z.infer<typeof contactReassignmentResultSchema>
export type DeletionContext = { client: SupabaseClient; session: Session; signal: AbortSignal }
export type DeletionAccess = z.infer<typeof deletionAccessSchema>
export type DeletionPlan = z.infer<typeof planSchema>
export type DeletionReceipt = z.infer<typeof deletionReceiptSchema>
export type DeletionAttempt = { target: string; plan_id: string; request_id: string }

function parsePlan(data: unknown, expectedKind: DeletableKind, targetId: string): DeletionPlan {
  const parsed = planSchema.parse(data)
  if (parsed.kind !== expectedKind || parsed.id !== targetId) throw new Error('target_mismatch')
  return parsed
}

export function parseDeletionReceipt(
  expectedKind: string,
  data: unknown,
  targetId: string,
  operationId?: string,
): DeletionReceipt {
  const parsed = deletionReceiptSchema.parse(data)
  if (
    parsed.kind !== expectedKind ||
    parsed.id !== targetId ||
    (operationId && parsed.operation_id !== operationId)
  ) {
    throw new Error('receipt_mismatch')
  }
  return parsed
}

export function checkDeletionAttempt(
  checked: Pick<DeletionPlan, 'can_confirm' | 'blockers' | 'expires_at' | 'plan_id'>,
  targetId: string,
  acknowledged: boolean,
  confirmationText: string,
  options?: { trim?: boolean },
): DeletionAttempt {
  const text = options?.trim === false ? confirmationText : confirmationText.trim()
  if (!checked.can_confirm || checked.blockers.length > 0 || !acknowledged || text !== 'DELETE') {
    throw new Error('confirmation_required')
  }
  if (Date.parse(checked.expires_at) <= Date.now()) {
    throw new Error('review_expired')
  }
  return { target: targetId, plan_id: checked.plan_id, request_id: safeRandomUuid() }
}

export async function deletionRequest(
  { client, session, signal }: DeletionContext,
  path: string,
  body?: Record<string, string>,
  options?: { mapError?: (error: { context?: { status?: number } }) => Error },
) {
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const { data, error } = await client.functions.invoke('accounts/v1/deletions/' + path, {
    method: body ? 'POST' : 'GET',
    ...(body ? { body } : {}),
    signal,
    headers: { Authorization: 'Bearer ' + session.access_token },
  })
  signal.throwIfAborted()
  if (error) {
    if (options?.mapError) throw options.mapError(error)
    await attachProblemDetails(error)
    throw error
  }
  await assertCurrent(client, session)
  signal.throwIfAborted()
  return data
}

export async function deletionAccess(ctx: DeletionContext): Promise<DeletionAccess> {
  return fetchPortalQuery(
    {
      userId: ctx.session.user.id,
      key: 'deletion:access',
      ttlMs: 60_000,
      signal: ctx.signal,
    },
    async (sharedSignal) =>
      deletionAccessSchema.parse(await deletionRequest({ ...ctx, signal: sharedSignal }, 'access')),
  )
}

export async function previewEntityDeletion(
  ctx: DeletionContext,
  kind: DeletableKind,
  targetId: string,
): Promise<DeletionPlan> {
  const validKind = deletableKindSchema.parse(kind)
  const validId = idSchema.parse(targetId)
  const data = await deletionRequest(ctx, 'preview', { kind: validKind, id: validId })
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
  return checkDeletionAttempt(checked, validTarget, acknowledged, confirmationText)
}

// Reusing the exact plan and request ID is the only safe retry after a lost response.
export async function confirmEntityDeletion(
  ctx: DeletionContext,
  kind: DeletableKind,
  attempt: DeletionAttempt,
): Promise<DeletionReceipt> {
  const validKind = deletableKindSchema.parse(kind)
  const validTarget = idSchema.parse(attempt.target)
  const data = await deletionRequest(ctx, 'confirm', {
    plan_id: idSchema.parse(attempt.plan_id),
    request_id: idSchema.parse(attempt.request_id),
    confirmation: 'DELETE',
  })
  return parseDeletionReceipt(validKind, data, validTarget)
}

export async function resumeEntityDeletion(
  ctx: DeletionContext,
  kind: DeletableKind,
  receipt: DeletionReceipt,
): Promise<DeletionReceipt> {
  const validKind = deletableKindSchema.parse(kind)
  const current = parseDeletionReceipt(validKind, receipt, receipt.id)
  if (current.status === 'completed') throw new Error('already_completed')
  const data = await deletionRequest(ctx, 'operations/' + current.operation_id, {})
  return parseDeletionReceipt(validKind, data, current.id, current.operation_id)
}

export async function deletionContactChoices(
  ctx: DeletionContext,
  planId: string,
  options?: { search?: string; afterId?: string | null },
): Promise<ContactChoicesResponse> {
  const validPlanId = idSchema.parse(planId)
  const search = options?.search?.trim() ?? ''
  const afterId = options?.afterId ? idSchema.parse(options.afterId) : null
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  // deletion_contact_choices is not yet registered in shared/generated/rust/rpc-map.ts.
  const data = await sessionRequest(
    ctx.client,
    ctx.session,
    'deletion_contact_choices',
    { p_plan_id: validPlanId, p_search: search || null, p_after_id: afterId },
    ctx.signal,
  )
  ctx.signal.throwIfAborted()
  await assertCurrent(ctx.client, ctx.session)
  return contactChoicesResponseSchema.parse(data)
}

export async function reassignOrganisationContact(
  ctx: DeletionContext,
  planId: string,
  replacementId: string | null,
): Promise<ContactReassignmentResult> {
  const validPlanId = idSchema.parse(planId)
  const validReplacement = replacementId === null ? null : idSchema.parse(replacementId)
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  // reassign_organisation_contact is not yet registered in shared/generated/rust/rpc-map.ts.
  const data = await sessionRequest(
    ctx.client,
    ctx.session,
    'reassign_organisation_contact',
    { p_plan_id: validPlanId, p_replacement_id: validReplacement },
    ctx.signal,
  )
  ctx.signal.throwIfAborted()
  await assertCurrent(ctx.client, ctx.session)
  return contactReassignmentResultSchema.parse(data)
}

const deletionDomainPrefixes: Partial<Record<DeletableKind, readonly string[]>> = {
  account: ['people:', 'companies:', 'dashboard'],
  announcement: ['announcements:', 'dashboard'],
  assignment: ['orders:', 'agenda', 'course-list:', 'dashboard'],
  availability: ['agenda'],
  building_block: ['templates:', 'course-list:'],
  chat_room: ['chat:'],
  contract: ['contracts:', 'companies:'],
  course_review: ['course-detail:', 'dashboard'],
  course_run: [
    'course-list:',
    'course-facets',
    'course-readiness-batch:',
    'course-detail:',
    'agenda',
    'orders:',
    'dashboard',
  ],
  course_session: ['course-list:', 'course-detail:', 'agenda'],
  course_template: ['templates:', 'course-list:', 'course-facets'],
  document: ['files:'],
  forum_post: ['forum:'],
  forum_thread: ['forum:'],
  global_event: ['agenda', 'dashboard'],
  invoice: ['finance:'],
  job: ['orders:', 'course-list:', 'agenda', 'dashboard'],
  message: ['chat:'],
  organisation: ['companies:', 'course-facets', 'orders:', 'dashboard'],
  organisation_contact: ['companies:'],
  personal_event: ['agenda', 'dashboard'],
  resource_comment: ['course-detail:', 'files:'],
  saved_job_view: ['orders:'],
  topic: ['topics:', 'templates:'],
  wiki_page: ['wiki:'],
}

export function invalidateDeletionDomain(kind: DeletableKind): void {
  const prefixes = deletionDomainPrefixes[kind] ?? []
  invalidateDomainQueries('deletion:access', ...prefixes)
}

export type DeletionFailure =
  | 'session'
  | 'denied'
  | 'changed'
  | 'misconfigured'
  | 'invalid_response'
  | 'unavailable'

export const deletionFailureMessages: Record<DeletionFailure, string> = {
  session: 'Deine Sitzung hat sich geändert. Bitte melde dich erneut an.',
  denied: 'Du hast keine Berechtigung für diese endgültige Löschung.',
  changed: 'Die Löschvorschau ist abgelaufen oder der Datensatz wurde geändert. Bitte prüfe erneut.',
  misconfigured:
    'Der Löschdienst ist falsch konfiguriert oder der Endpunkt wurde nicht gefunden (HTTP 404/405).',
  invalid_response: 'Die Antwort des Löschdienstes entspricht nicht dem erwarteten Format.',
  unavailable: 'Der Löschdienst ist derzeit nicht erreichbar. Bitte versuche es erneut.',
}

function problemStringField(error: unknown, key: 'code' | 'detail' | 'error' | 'type'): string {
  if (typeof error !== 'object' || error === null || !(key in error)) return ''
  const value = (error as Record<string, unknown>)[key]
  return typeof value === 'string' ? value : ''
}

function coerceRequestId(raw: unknown): string | undefined {
  if (typeof raw === 'number' && Number.isFinite(raw)) {
    return normalizeRequestId(String(raw))
  }
  return normalizeRequestId(raw)
}

function headerRequestId(headers: unknown): string | undefined {
  if (typeof headers !== 'object' || headers === null || !('get' in headers)) return undefined
  const get = (headers as { get?: unknown }).get
  if (typeof get !== 'function') return undefined
  return coerceRequestId(get.call(headers, 'x-request-id'))
}

/** Extracts and normalizes a string or finite numeric correlation ID from a deletion error. */
export function extractDeletionRequestId(error: unknown): string | undefined {
  if (typeof error !== 'object' || error === null) return undefined
  const rec = error as {
    request_id?: unknown
    requestId?: unknown
    details?: unknown
    context?: unknown
  }
  const direct = coerceRequestId(rec.request_id) ?? coerceRequestId(rec.requestId)
  if (direct) return direct
  if (typeof rec.details === 'object' && rec.details !== null) {
    const details = rec.details as { request_id?: unknown; requestId?: unknown }
    const fromDetails = coerceRequestId(details.request_id) ?? coerceRequestId(details.requestId)
    if (fromDetails) return fromDetails
  }
  if (typeof rec.context === 'object' && rec.context !== null && 'headers' in rec.context) {
    return headerRequestId((rec.context as { headers?: unknown }).headers)
  }
  return undefined
}

function problemStatus(error: unknown): number | undefined {
  if (typeof error !== 'object' || error === null) return undefined
  const record = error as { status?: unknown; context?: { status?: unknown } | null }
  if (typeof record.context?.status === 'number' && Number.isFinite(record.context.status)) {
    return record.context.status
  }
  if (typeof record.status === 'number' && Number.isFinite(record.status)) {
    return record.status
  }
  return undefined
}

function isSchemaMismatchError(error: unknown, message: string): boolean {
  if (message === 'target_mismatch' || message === 'receipt_mismatch') return true
  if (error instanceof z.ZodError) return true
  if (typeof error !== 'object' || error === null) return false
  if ('name' in error && String((error as { name?: unknown }).name) === 'ZodError') return true
  return 'issues' in error && Array.isArray((error as { issues?: unknown }).issues)
}

async function attachProblemDetails(error: unknown): Promise<void> {
  if (typeof error !== 'object' || error === null || !Object.isExtensible(error)) return
  const response = 'context' in error && error.context instanceof Response ? error.context : undefined
  if (!response) return
  const bodyJson = await response
    .clone()
    .json()
    .catch(() => null)
  const problem = bodyJson && typeof bodyJson === 'object' ? (bodyJson as Record<string, unknown>) : undefined
  const target = error as Record<string, unknown>
  const status =
    typeof problem?.status === 'number' && Number.isFinite(problem.status) ? problem.status : response.status
  if (target.status === undefined) target.status = status
  for (const key of ['detail', 'error', 'code', 'type'] as const) {
    if (typeof problem?.[key] === 'string' && target[key] === undefined) {
      target[key] = problem[key]
    }
  }
  const reqId =
    coerceRequestId(problem?.request_id) ??
    coerceRequestId(problem?.requestId) ??
    headerRequestId(response.headers)
  if (reqId) {
    recordErrorRequestId(reqId)
    if (target.request_id === undefined) target.request_id = reqId
    if (target.requestId === undefined) target.requestId = reqId
  }
}

export function deletionFailure(error: unknown): DeletionFailure {
  const message = error instanceof Error ? error.message : ''
  const code = problemStringField(error, 'code')
  const detail = problemStringField(error, 'detail')
  const errText = problemStringField(error, 'error')
  const status = problemStatus(error)
  if (
    status === 401 ||
    message === 'session_changed' ||
    code === 'session_changed' ||
    detail === 'session_changed' ||
    errText === 'session_changed'
  ) {
    return 'session'
  }
  if (
    status === 403 ||
    message === 'denied' ||
    code === 'denied' ||
    code === '42501' ||
    detail === 'denied' ||
    errText === 'denied'
  ) {
    return 'denied'
  }
  if (
    status === 409 ||
    status === 400 ||
    message === 'review_expired' ||
    code === 'review_expired' ||
    detail === 'review_expired' ||
    errText === 'review_expired'
  ) {
    return 'changed'
  }
  if (
    status === 404 ||
    status === 405 ||
    message === 'config_error' ||
    message === 'not_configured' ||
    code === 'config_error' ||
    code === 'not_configured' ||
    detail === 'config_error' ||
    errText === 'config_error'
  ) {
    return 'misconfigured'
  }
  if (isSchemaMismatchError(error, message)) {
    return 'invalid_response'
  }
  return 'unavailable'
}

/** Formats a deletion failure message with an optional coerced request reference suffix. */
export function formatDeletionFailure(
  error: unknown,
  messages: Record<DeletionFailure, string> = deletionFailureMessages,
): string {
  const kind = deletionFailure(error)
  return formatErrorWithRequestId(messages[kind], extractDeletionRequestId(error))
}
