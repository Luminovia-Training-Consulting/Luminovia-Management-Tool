import { DateTime } from 'luxon'
import { z } from 'zod'
import { downloadCsv } from './csv-export'
import { formatDateTimeDe, getNumberFormatter } from './format-cache'
import { accessDenied, scopedRpc, type RequestContext } from './scoped-rpc'

export const timesheetStates = ['draft', 'submitted', 'approved', 'rejected'] as const
export const timesheetStateSchema = z.enum(timesheetStates)
export type TimesheetState = z.infer<typeof timesheetStateSchema>

export const timesheetActions = ['submit', 'approve', 'reject', 'request_correction'] as const
export const timesheetActionSchema = z.enum(timesheetActions)
export type TimesheetAction = z.infer<typeof timesheetActionSchema>

export const timesheetStateLabels: Record<TimesheetState, string> = {
  draft: 'Entwurf',
  submitted: 'Eingereicht',
  approved: 'Freigegeben',
  rejected: 'Abgelehnt',
}

export const timesheetActionLabels: Record<TimesheetAction, string> = {
  submit: 'Einreichen',
  approve: 'Freigeben',
  reject: 'Ablehnen',
  request_correction: 'Korrektur anfordern',
}

const uuidSchema = z.uuid()
const isoDateSchema = z.iso.date()
const isoInstantSchema = z.iso.datetime({ offset: true })

export const timesheetSchema = z.object({
  id: uuidSchema,
  session_id: uuidSchema,
  lecturer_id: uuidSchema,
  starts_at: isoInstantSchema,
  ends_at: isoInstantSchema,
  break_minutes: z.int().nonnegative(),
  note: z.string(),
  state: timesheetStateSchema,
  version: z.int().positive(),
  reviewed_by: uuidSchema.nullable(),
  reviewed_at: isoInstantSchema.nullable(),
  review_note: z.string(),
  created_at: isoInstantSchema,
  updated_at: isoInstantSchema,
  claim_id: uuidSchema,
  job_id: uuidSchema,
  title: z.string(),
  lecturer_name: z.string(),
  time_zone: z.string(),
  minutes: z.int(),
})
export type Timesheet = z.infer<typeof timesheetSchema>

export const timesheetSessionSchema = z.object({
  id: uuidSchema,
  claim_id: uuidSchema,
  job_id: uuidSchema,
  title: z.string(),
  starts_at: isoInstantSchema,
  ends_at: isoInstantSchema,
  time_zone: z.string(),
  editable: z.boolean(),
})
export type TimesheetSession = z.infer<typeof timesheetSessionSchema>

export const timesheetPeriodResponseSchema = z.object({
  time_zone: z.string(),
  can_review: z.boolean(),
  items: z.array(timesheetSchema).max(500),
  sessions: z.array(timesheetSessionSchema).max(500),
})
export type TimesheetPeriodResponse = z.infer<typeof timesheetPeriodResponseSchema>

export const timesheetHistoryEntrySchema = z.object({
  id: uuidSchema,
  timesheet_id: uuidSchema,
  actor_id: uuidSchema.nullable(),
  action: z.string(),
  before_state: z.unknown().nullable(),
  after_state: z.unknown(),
  created_at: isoInstantSchema,
})
export type TimesheetHistoryEntry = z.infer<typeof timesheetHistoryEntrySchema>

export const timesheetPeriodSchema = z
  .object({
    from: isoDateSchema,
    until: isoDateSchema,
    all: z.boolean().optional(),
  })
  .refine(
    (value) => {
      const start = DateTime.fromISO(value.from, { zone: 'UTC' })
      const end = DateTime.fromISO(value.until, { zone: 'UTC' })
      if (!start.isValid || !end.isValid) return false
      if (start.toISODate() !== value.from || end.toISODate() !== value.until) return false
      const days = end.diff(start, 'days').days
      return days >= 1 && days <= 93
    },
    { message: 'period_invalid' },
  )
export type TimesheetPeriod = z.infer<typeof timesheetPeriodSchema>

export const timesheetSavePayloadSchema = z
  .object({
    session_id: uuidSchema,
    starts_at: isoInstantSchema,
    ends_at: isoInstantSchema,
    break_minutes: z.int().nonnegative(),
    note: z
      .string()
      .max(2000)
      .refine((value) => !value.includes('\0'), { message: 'note_invalid' }),
  })
  .refine(
    (value) => {
      const startMs = Date.parse(value.starts_at)
      const endMs = Date.parse(value.ends_at)
      if (!Number.isFinite(startMs) || !Number.isFinite(endMs)) return false
      const elapsedMs = endMs - startMs
      if (elapsedMs <= 0 || elapsedMs > 86_400_000) return false
      return Math.floor(elapsedMs / 60_000) > value.break_minutes
    },
    { message: 'interval_invalid' },
  )
export type TimesheetSavePayload = z.infer<typeof timesheetSavePayloadSchema>

export const timesheetManageInputSchema = z
  .object({
    id: uuidSchema,
    action: timesheetActionSchema,
    requestId: uuidSchema,
    expectedVersion: z.int().positive(),
    reason: z
      .string()
      .max(1000)
      .refine((value) => !value.includes('\0'), { message: 'reason_invalid' })
      .optional(),
  })
  .refine(
    (value) => {
      if (value.action === 'reject' || value.action === 'request_correction') {
        return (value.reason?.trim().length ?? 0) >= 5
      }
      return true
    },
    { message: 'reason_required' },
  )
export type TimesheetManageInput = z.infer<typeof timesheetManageInputSchema>

export function defaultTimesheetPeriod(now = new Date()): { from: string; until: string } {
  const local = DateTime.fromJSDate(now)
  const start = local.startOf('month')
  const until = start.plus({ months: 1 })
  return { from: start.toISODate()!, until: until.toISODate()! }
}

export function isValidTimesheetPeriod(from: string, until: string): boolean {
  return timesheetPeriodSchema.safeParse({ from, until }).success
}

export function toLocalDatetimeInput(iso: string, timeZone: string): string {
  const parsed = DateTime.fromISO(iso, { setZone: true }).setZone(timeZone || 'UTC')
  if (!parsed.isValid) return ''
  return parsed.toFormat("yyyy-MM-dd'T'HH:mm")
}

export function fromLocalDatetimeInput(localValue: string, timeZone: string): string | null {
  const trimmed = localValue.trim()
  if (!trimmed) return null
  const parsed = DateTime.fromISO(trimmed, { zone: timeZone || 'UTC' })
  if (!parsed.isValid) return null
  return parsed.toUTC().toISO({ suppressMilliseconds: false })
}

export function formatTimesheetMinutes(minutes: number): string {
  if (!Number.isFinite(minutes) || minutes < 0) return '–'
  const hours = Math.floor(minutes / 60)
  const rest = Math.round(minutes % 60)
  const fmt = getNumberFormatter('de-DE', { maximumFractionDigits: 0 })
  return `${fmt.format(hours)} Std. ${String(rest).padStart(2, '0')} Min.`
}

export async function fetchTimesheets(
  ctx: RequestContext,
  params: TimesheetPeriod,
): Promise<TimesheetPeriodResponse> {
  const valid = timesheetPeriodSchema.parse(params)
  const raw = await scopedRpc(ctx, 'timesheets', {
    p_from: valid.from,
    p_until: valid.until,
    p_all: valid.all ?? false,
  })
  return timesheetPeriodResponseSchema.parse(raw)
}

export async function saveTimesheet(
  ctx: RequestContext,
  input: { id: string; expectedVersion: number; payload: TimesheetSavePayload },
): Promise<Timesheet> {
  const id = uuidSchema.parse(input.id).toLowerCase()
  const expectedVersion = z.int().nonnegative().parse(input.expectedVersion)
  const payload = timesheetSavePayloadSchema.parse(input.payload)
  const raw = await scopedRpc(ctx, 'save_timesheet', {
    p_id: id,
    p_expected_version: expectedVersion,
    p_payload: {
      ...payload,
      session_id: payload.session_id.toLowerCase(),
    },
  })
  return timesheetSchema.parse(raw)
}

export async function manageTimesheet(ctx: RequestContext, input: TimesheetManageInput): Promise<Timesheet> {
  const valid = timesheetManageInputSchema.parse(input)
  const raw = await scopedRpc(ctx, 'manage_timesheet', {
    p_id: valid.id.toLowerCase(),
    p_action: valid.action,
    p_request_id: valid.requestId.toLowerCase(),
    p_expected_version: valid.expectedVersion,
    p_reason: valid.reason ?? '',
  })
  return timesheetSchema.parse(raw)
}

export async function fetchTimesheetHistory(
  ctx: RequestContext,
  id: string,
): Promise<TimesheetHistoryEntry[]> {
  const validId = uuidSchema.parse(id).toLowerCase()
  const raw = await scopedRpc(ctx, 'timesheet_history', { p_id: validId })
  return z.array(timesheetHistoryEntrySchema).parse(raw)
}

export const timesheetCsvHeaders = [
  'ID',
  'Termin',
  'Lehrkraft',
  'Beginn',
  'Ende',
  'Pause (Min.)',
  'Netto (Min.)',
  'Status',
  'Zeitzone',
  'Notiz',
  'Prüfvermerk',
] as const

export function timesheetCsvRows(items: readonly Timesheet[]): (string | number)[][] {
  return items.map((item) => [
    item.id,
    item.title,
    item.lecturer_name,
    formatDateTimeDe(item.starts_at, item.time_zone),
    formatDateTimeDe(item.ends_at, item.time_zone),
    item.break_minutes,
    item.minutes,
    timesheetStateLabels[item.state],
    item.time_zone,
    item.note,
    item.review_note,
  ])
}

export function exportTimesheetsCsv(items: readonly Timesheet[], from: string, until: string): void {
  downloadCsv(`stundennachweise-${from}-${until}.csv`, timesheetCsvHeaders, timesheetCsvRows(items))
}

export function timesheetError(error: unknown): 'denied' | 'conflict' | 'invalid' | 'unavailable' {
  if (accessDenied(error)) return 'denied'
  if (error instanceof z.ZodError) return 'invalid'
  if (typeof error === 'object' && error !== null) {
    const status = 'status' in error ? Number(error.status) : undefined
    const code = 'code' in error && typeof error.code === 'string' ? error.code : ''
    if (status === 409 || code === '40001' || code === '23505' || code === 'conflict') return 'conflict'
    if (status === 400 || code === '22P02' || code === 'bad_request') return 'invalid'
  }
  return 'unavailable'
}
