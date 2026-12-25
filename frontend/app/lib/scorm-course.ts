/** Published SCORM 1.2 package projections, CMI schemas, and course-scoped RPC helpers. */
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { sessionRequestRaw } from './order-request'
import { withReadRetry } from './read-retry'

export const scormLessonSchema = z.strictObject({
  id: z.string().min(1).max(160),
  title: z.string().min(1).max(200),
})

export const scormPackageSchema = z.strictObject({
  id: z.uuid(),
  title: z.string().min(1).max(200),
  sha256: z.string().regex(/^[0-9a-f]{64}$/),
  lessons: z.array(scormLessonSchema).min(1).max(100),
  completed: z.array(z.string()).max(100),
  playback: z.literal('runtime').optional(),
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
