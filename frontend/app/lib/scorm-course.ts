/** Published SCORM 1.2 package projections, CMI schemas, and course-scoped RPC helpers. */
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { sessionRequestRaw } from './order-request'
import { withReadRetry } from './read-retry'
import {
  formatIso8601Duration,
  normalizeScorm2004Cmi,
  parseIso8601DurationSeconds,
  type Scorm2004Cmi,
} from './lms-advanced'

export const scormLessonSchema = z.strictObject({
  id: z.string().min(1).max(160),
  title: z.string().min(1).max(200),
})

export const scormCmi5MetaSchema = z.strictObject({
  registration: z.string().max(255).optional(),
  activityId: z.string().max(512).optional(),
  moveOn: z
    .enum(['passed', 'completed', 'completed_and_passed', 'completed_or_passed', 'not_applicable'])
    .optional(),
})

export const scormPackageSchema = z.strictObject({
  id: z.uuid(),
  title: z.string().min(1).max(200),
  sha256: z.string().regex(/^[0-9a-f]{64}$/),
  lessons: z.array(scormLessonSchema).min(1).max(100),
  completed: z.array(z.string()).max(100),
  playback: z.literal('runtime').optional(),
  scorm_version: z.enum(['1.2', '2004']).optional(),
  cmi5: scormCmi5MetaSchema.optional(),
})

export const scormPackageListSchema = z.strictObject({
  can_publish: z.boolean(),
  can_complete: z.boolean(),
  packages: z.array(scormPackageSchema).max(20),
})

export const lessonRuntimeStateSchema = z.strictObject({
  revision: z.number().int().nonnegative(),
  cmi: z.record(z.string(), z.string()),
  total_elapsed_cs: z.number().int().nonnegative().max(3_599_999_999),
  student_id: z.string().max(64),
  can_write: z.boolean(),
})

/** Exact 8 SCORM 1.2 CMI keys accepted by backend materials/runtime.rs. */
export const scormCommitPayloadSchema = z.strictObject({
  'cmi.core.lesson_status': z.enum([
    'passed',
    'completed',
    'failed',
    'incomplete',
    'browsed',
    'not attempted',
  ]),
  'cmi.core.lesson_location': z.string().max(255),
  'cmi.suspend_data': z.string().max(4096),
  'cmi.core.score.raw': z.string().max(12),
  'cmi.core.score.min': z.string().max(12),
  'cmi.core.score.max': z.string().max(12),
  'cmi.core.exit': z.enum(['', 'time-out', 'suspend', 'logout']),
  'cmi.core.session_time': z.string().max(13),
})

export type CourseScormPackage = z.infer<typeof scormPackageSchema>
export type ScormPackageList = z.infer<typeof scormPackageListSchema>
export type ScormRuntimeState = z.infer<typeof lessonRuntimeStateSchema>
export type ScormCommitPayload = z.infer<typeof scormCommitPayloadSchema>
export type ScormCmi5Meta = z.infer<typeof scormCmi5MetaSchema>

function formatScorm12Score(value: number | null): string {
  if (value === null || !Number.isFinite(value) || value < 0 || value > 100) return ''
  const rounded = Math.round(value * 100) / 100
  return String(rounded).slice(0, 12)
}

function truncateChars(input: string, maxChars: number): string {
  const chars = [...input]
  return chars.length > maxChars ? chars.slice(0, maxChars).join('') : input
}

function parseOptionalNumber(raw: string | undefined): number | null {
  if (!raw?.trim()) return null
  const num = Number(raw)
  return Number.isFinite(num) ? num : null
}

/** Hydrates a SCORM 2004 CMI snapshot from persisted runtime state (1.2 or 2004 keys). */
export function scorm2004InitialCmi(state: ScormRuntimeState | null): Partial<Scorm2004Cmi> {
  if (!state) return {}
  const cmi = state.cmi
  const lessonStatus = cmi['cmi.core.lesson_status'] ?? ''
  const completionRaw =
    cmi['cmi.completion_status'] ??
    (lessonStatus === 'completed' || lessonStatus === 'passed'
      ? 'completed'
      : lessonStatus === 'incomplete'
        ? 'incomplete'
        : lessonStatus === 'not attempted'
          ? 'not attempted'
          : 'unknown')
  const successRaw =
    cmi['cmi.success_status'] ??
    (lessonStatus === 'passed' ? 'passed' : lessonStatus === 'failed' ? 'failed' : 'unknown')
  const exitRaw = cmi['cmi.exit'] ?? cmi['cmi.core.exit'] ?? ''
  return normalizeScorm2004Cmi({
    completion_status: completionRaw as Scorm2004Cmi['completion_status'],
    success_status: successRaw as Scorm2004Cmi['success_status'],
    score_scaled: parseOptionalNumber(cmi['cmi.score.scaled']),
    score_raw: parseOptionalNumber(cmi['cmi.score.raw'] ?? cmi['cmi.core.score.raw']),
    score_min: parseOptionalNumber(cmi['cmi.score.min'] ?? cmi['cmi.core.score.min']),
    score_max: parseOptionalNumber(cmi['cmi.score.max'] ?? cmi['cmi.core.score.max']),
    progress_measure: parseOptionalNumber(cmi['cmi.progress_measure']),
    total_time: formatIso8601Duration(state.total_elapsed_cs / 100),
    location: cmi['cmi.location'] ?? cmi['cmi.core.lesson_location'] ?? '',
    suspend_data: cmi['cmi.suspend_data'] ?? '',
    exit: exitRaw as Scorm2004Cmi['exit'],
  })
}

/** Projects a SCORM 2004 CMI snapshot onto the 8-key payload accepted by save_course_scorm_runtime. */
export function scorm2004ToCommitPayload(input: Partial<Scorm2004Cmi>): ScormCommitPayload {
  const cmi = normalizeScorm2004Cmi(input)
  const lessonStatus: ScormCommitPayload['cmi.core.lesson_status'] =
    cmi.success_status === 'passed'
      ? 'passed'
      : cmi.success_status === 'failed'
        ? 'failed'
        : cmi.completion_status === 'completed'
          ? 'completed'
          : cmi.completion_status === 'incomplete'
            ? 'incomplete'
            : 'not attempted'
  const rawScore =
    cmi.score_raw !== null
      ? formatScorm12Score(cmi.score_raw)
      : cmi.score_scaled !== null
        ? formatScorm12Score(Math.max(0, Math.min(1, cmi.score_scaled)) * 100)
        : ''
  const exit: ScormCommitPayload['cmi.core.exit'] = cmi.exit === 'normal' ? '' : cmi.exit
  const sessionSecs = parseIso8601DurationSeconds(cmi.session_time) ?? 0
  const sessionCs = Math.round(Math.max(0, sessionSecs) * 100)
  return scormCommitPayloadSchema.parse({
    'cmi.core.lesson_status': lessonStatus,
    'cmi.core.lesson_location': truncateChars(cmi.location, 255),
    'cmi.suspend_data': truncateChars(cmi.suspend_data, 4096),
    'cmi.core.score.raw': rawScore,
    'cmi.core.score.min': formatScorm12Score(cmi.score_min),
    'cmi.core.score.max': formatScorm12Score(cmi.score_max),
    'cmi.core.exit': exit,
    'cmi.core.session_time': scormTotalTime(sessionCs),
  })
}

export const scormErrorMessages: Readonly<Record<string, string>> = {
  file_size: 'Die Datei ist zu klein oder überschreitet das Limit von 10 MiB.',
  invalid_archive: 'Die ZIP-Datei konnte nicht als gültiges SCORM-Paket gelesen werden.',
  archive_limits: 'Das Paket überschreitet zulässige Größen-, Datei- oder Kompressionsgrenzen.',
  unsafe_paths: 'Das Paket enthält unzulässige oder mehrdeutige Dateipfade.',
  invalid_manifest: 'Die Datei imsmanifest.xml ist ungültig oder unvollständig.',
  unsupported_manifest: 'Nur SCORM-1.2-Pakete mit eindeutiger Standardorganisation werden unterstützt.',
  missing_resources: 'Im Manifest referenzierte Dateien fehlen im Archiv.',
  unsupported_playback:
    'Mindestens eine Startseite enthält nicht unterstützte Inhalte für die statische Wiedergabe.',
}

export function scormTotalTime(centiseconds: number): string {
  const safe = Math.max(0, Math.min(3_599_999_999, Math.trunc(centiseconds)))
  const hours = String(Math.floor(safe / 360000)).padStart(4, '0')
  const minutes = String(Math.floor((safe % 360000) / 6000)).padStart(2, '0')
  const seconds = String(Math.floor((safe % 6000) / 100)).padStart(2, '0')
  return `${hours}:${minutes}:${seconds}.${String(safe % 100).padStart(2, '0')}`
}

export async function loadCourseScormPackages(
  client: SupabaseClient,
  session: Session,
  runId: string,
  signal: AbortSignal,
): Promise<ScormPackageList> {
  const data = await withReadRetry(
    () => sessionRequestRaw(client, session, 'course_scorm_packages', { p_run_id: runId }, signal),
    { signal },
  )
  return scormPackageListSchema.parse(data)
}

export async function changeCourseScormPackage(
  client: SupabaseClient,
  session: Session,
  runId: string,
  versionId: string,
  action: 'publish' | 'withdraw' | 'complete',
  payload: Record<string, unknown>,
  signal: AbortSignal,
): Promise<void> {
  const data = await sessionRequestRaw(
    client,
    session,
    'course_scorm_action',
    {
      p_run_id: runId,
      p_version_id: versionId,
      p_action: action,
      p_payload: payload,
    },
    signal,
  )
  if (data !== true) throw new Error('scorm_action_failed')
}

export async function readCourseScormRuntime(
  client: SupabaseClient,
  session: Session,
  input: { runId: string; versionId: string; itemId: string },
  signal: AbortSignal,
): Promise<ScormRuntimeState> {
  const data = await withReadRetry(
    () =>
      sessionRequestRaw(
        client,
        session,
        'read_course_scorm_runtime',
        {
          p_run_id: input.runId,
          p_version_id: input.versionId,
          p_item_id: input.itemId,
        },
        signal,
      ),
    { signal },
  )
  return lessonRuntimeStateSchema.parse(data)
}

export async function saveCourseScormRuntime(
  client: SupabaseClient,
  session: Session,
  input: {
    runId: string
    versionId: string
    itemId: string
    sessionId: string
    expectedRevision: number
    cmi: ScormCommitPayload
  },
  signal: AbortSignal,
): Promise<number> {
  const data = await sessionRequestRaw(
    client,
    session,
    'save_course_scorm_runtime',
    {
      p_run_id: input.runId,
      p_version_id: input.versionId,
      p_item_id: input.itemId,
      p_session_id: input.sessionId,
      p_expected_revision: input.expectedRevision,
      p_cmi: scormCommitPayloadSchema.parse(input.cmi),
    },
    signal,
  )
  return z.number().int().positive().parse(data)
}
