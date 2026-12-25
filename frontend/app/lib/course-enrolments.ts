import { z } from 'zod'
import { courseRpc } from './course-request'
import { downloadCsv } from './csv-export'
import { assertCurrent } from './portal-setup'
import type { WorkspaceContext } from './course-workspace'
import { abortSignalAny, abortSignalTimeout } from './abort-signal'

const uuid = z.uuid()

export const enrolmentStatusSchema = z.enum(['enrolled', 'completed', 'removed'])
export type EnrolmentStatus = z.infer<typeof enrolmentStatusSchema>

export const enrolmentStatusLabels: Record<EnrolmentStatus, string> = {
  enrolled: 'Eingeschrieben',
  completed: 'Abgeschlossen',
  removed: 'Entfernt',
}

export const enrolmentImportIdPattern = /^LV(?:-[0-9A-F]{4}){5}$/

export const courseEnrolmentSchema = z.object({
  user_id: uuid,
  display_name: z.string(),
  status: enrolmentStatusSchema,
  updated_at: z.iso.datetime({ offset: true }).optional(),
})
export type CourseEnrolment = z.infer<typeof courseEnrolmentSchema>

export const enrolmentCandidateSchema = z.object({
  user_id: uuid,
  display_name: z.string(),
  luminovia_user_id: z.string(),
})
export type EnrolmentCandidate = z.infer<typeof enrolmentCandidateSchema>

export const courseWithdrawalWindowSchema = z.strictObject({
  deadline_at: z.iso.datetime({ offset: true }).nullable(),
  can_withdraw: z.boolean(),
})
export type CourseWithdrawalWindow = z.infer<typeof courseWithdrawalWindowSchema>

export const courseParticipationReportSchema = z.strictObject({
  course_id: uuid,
  session_count: z.int().nonnegative(),
  rows: z
    .array(
      z.strictObject({
        user_id: uuid,
        participant_id: z.string(),
        name: z.string(),
        enrolment: z.enum(['enrolled', 'completed']),
        present: z.int().nonnegative(),
        absent: z.int().nonnegative(),
        excused: z.int().nonnegative(),
        completion: z.enum(['issued', 'revoked', 'not_issued']),
      }),
    )
    .max(200),
  next_after: uuid.nullable(),
})
export type CourseParticipationReport = z.infer<typeof courseParticipationReportSchema>

export const academyCompanyInvitationSchema = z.strictObject({
  course_id: uuid,
  email: z.email().max(254),
  display_name: z.string().trim().min(1).max(120),
  idempotency_key: uuid,
})
export type AcademyCompanyInvitationInput = z.infer<typeof academyCompanyInvitationSchema>

export function parseEnrolmentImportId(raw: string): string {
  const id = raw.trim().toUpperCase()
  if (!enrolmentImportIdPattern.test(id)) throw new Error('invalid_participant_id')
  return id
}

export function enrolmentErrorMessage(error: unknown): string {
  const details = error && typeof error === 'object' && 'details' in error ? String(error.details ?? '') : ''
  if (details === 'academy_course_unpublished') {
    return 'Bitte veröffentliche den Kurs, bevor du Teilnehmende anmeldest.'
  }
  if (details === 'academy_course_capacity_reached') {
    return 'Alle verfügbaren Plätze in diesem Kurs sind belegt.'
  }
  return 'Die Änderung wurde nicht bestätigt. Prüfe die aktuelle Firmenzuordnung und versuche es erneut.'
}

export function academyCompanyInviteEndpoint(supabaseUrl: string): URL {
  const endpoint = new URL(supabaseUrl)
  if (
    endpoint.username ||
    endpoint.password ||
    endpoint.search ||
    endpoint.hash ||
    (endpoint.protocol !== 'https:' &&
      !(endpoint.protocol === 'http:' && ['localhost', '127.0.0.1', '[::1]'].includes(endpoint.hostname)))
  ) {
    throw new Error('INVALID_INVITE_ENDPOINT')
  }
  endpoint.pathname =
    endpoint.pathname.replace(/\/$/, '') + '/functions/v1/accounts/v1/academy/company-invitations'
  return endpoint
}

export const participationCsvHeaders = [
  'Name',
  'Teilnehmenden-ID',
  'Teilnahmestatus',
  'Termine gesamt',
  'Anwesend',
  'Abwesend',
  'Entschuldigt',
  'Bescheinigung',
] as const

const reportCompletionLabels: Record<CourseParticipationReport['rows'][number]['completion'], string> = {
  issued: 'Ausgestellt',
  revoked: 'Widerrufen',
  not_issued: 'Nicht ausgestellt',
}

export function buildParticipationCsvRows(
  rows: readonly CourseParticipationReport['rows'][number][],
  sessionCount: number,
): string[][] {
  return rows.map((entry) => [
    entry.name,
    entry.participant_id,
    enrolmentStatusLabels[entry.enrolment],
    String(sessionCount),
    String(entry.present),
    String(entry.absent),
    String(entry.excused),
    reportCompletionLabels[entry.completion],
  ])
}

export async function readCourseEnrolments(ctx: WorkspaceContext, run: string): Promise<CourseEnrolment[]> {
  const data = await courseRpc(ctx, 'course_enrolments', { p_course_run_id: uuid.parse(run) })
  return z.array(courseEnrolmentSchema).parse(data)
}

export async function readEnrolmentCandidates(
  ctx: WorkspaceContext,
  run: string,
  search: string,
): Promise<EnrolmentCandidate[]> {
  const data = await courseRpc(ctx, 'course_enrolment_candidates', {
    p_course_run_id: uuid.parse(run),
    p_search: search.trim().slice(0, 120),
  })
  return z.array(enrolmentCandidateSchema).parse(data)
}

export async function manageCourseEnrolment(
  ctx: WorkspaceContext,
  run: string,
  userId: string,
  status: EnrolmentStatus,
): Promise<void> {
  await courseRpc(ctx, 'manage_course_enrolment', {
    p_course_run_id: uuid.parse(run),
    p_user_id: uuid.parse(userId),
    p_status: enrolmentStatusSchema.parse(status),
  })
}

export async function readWithdrawalWindow(
  ctx: WorkspaceContext,
  run: string,
): Promise<CourseWithdrawalWindow> {
  const data = await courseRpc(ctx, 'course_withdrawal_window', { p_course_run_id: uuid.parse(run) })
  return courseWithdrawalWindowSchema.parse(data)
}

export async function cancelOwnCourseEnrolment(ctx: WorkspaceContext, run: string): Promise<void> {
  await courseRpc(ctx, 'cancel_own_course_enrolment', { p_course_run_id: uuid.parse(run) })
}

export async function importEnrolmentRow(
  ctx: WorkspaceContext,
  run: string,
  luminoviaUserId: string,
  rowKey: string,
): Promise<void> {
  const saved = await courseRpc(ctx, 'import_table_row', {
    p_kind: 'enrolment',
    p_scope: uuid.parse(run),
    p_row_key: uuid.parse(rowKey),
    p_payload: { id: parseEnrolmentImportId(luminoviaUserId) },
  })
  if (saved !== true) throw new Error('IMPORT_UNCONFIRMED')
}

export async function exportParticipationReport(ctx: WorkspaceContext, run: string): Promise<number> {
  const parsedRun = uuid.parse(run)
  const rows: string[][] = []
  let after: string | null = null
  let sessionCount: number | undefined
  do {
    const previous: string | null = after
    const data = await courseRpc(ctx, 'academy_course_participation_report', {
      p_run_id: parsedRun,
      p_after_user_id: previous,
      p_limit: 200,
    })
    const page = courseParticipationReportSchema.parse(data)
    after = page.next_after
    if (
      page.course_id !== parsedRun ||
      (sessionCount !== undefined && sessionCount !== page.session_count) ||
      (after && (after !== page.rows.at(-1)?.user_id || (previous !== null && after <= previous)))
    ) {
      throw new Error('invalid_participation_cursor')
    }
    sessionCount = page.session_count
    rows.push(...buildParticipationCsvRows(page.rows, page.session_count))
  } while (after)
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  downloadCsv(`course-participation-${parsedRun}.csv`, participationCsvHeaders, rows)
  return rows.length
}

export async function sendAcademyCompanyInvitation(
  ctx: WorkspaceContext,
  run: string,
  input: { email: string; display_name: string; idempotency_key: string },
): Promise<'requested'> {
  const payload = academyCompanyInvitationSchema.parse({
    course_id: run,
    email: input.email.trim(),
    display_name: input.display_name.trim(),
    idempotency_key: input.idempotency_key,
  })
  const endpoint = academyCompanyInviteEndpoint(ctx.config.supabaseUrl)
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  const response = await fetch(endpoint, {
    method: 'POST',
    cache: 'no-store',
    credentials: 'omit',
    redirect: 'error',
    signal: abortSignalAny([ctx.signal, abortSignalTimeout(30_000)]),
    headers: {
      Authorization: 'Bearer ' + ctx.session.access_token,
      apikey: ctx.config.supabasePublishableKey,
      'Content-Type': 'application/json',
    },
    body: JSON.stringify(payload),
  })
  if (!response.ok) {
    throw Object.assign(new Error('HTTP ' + response.status), { status: response.status })
  }
  const body = z.object({ status: z.literal('requested') }).parse(await response.json())
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  return body.status
}
