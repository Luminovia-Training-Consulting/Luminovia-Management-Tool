/** Shared H5P playback schemas, host isolation check, and course-scoped RPC helpers. */
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { sessionRequestRaw } from './order-request'
import { withReadRetry } from './read-retry'

export const h5pProgressSchema = z.strictObject({
  completed: z.boolean(),
  score: z.number().finite().min(0).max(1).nullable(),
})

export const h5pPackageSchema = z.strictObject({
  id: z.uuid(),
  title: z.string().min(1).max(200),
  sha256: z.string().regex(/^[0-9a-f]{64}$/),
  progress: h5pProgressSchema.nullable(),
  practice: z.literal(true).optional(),
})

export const h5pCatalogueSchema = z.strictObject({
  can_publish: z.boolean(),
  can_complete: z.boolean(),
  packages: z.array(h5pPackageSchema),
})

export type CourseH5pPackage = z.infer<typeof h5pPackageSchema>
export type H5pProgress = z.infer<typeof h5pProgressSchema>
export type H5pCatalogue = z.infer<typeof h5pCatalogueSchema>

/** Validate the isolated H5P content host suffix and reject same-site deployments. */
export function h5pRuntimeHost(rawHost: string | undefined, siteHostname: string): string | null {
  const host = String(rawHost ?? '')
    .trim()
    .toLowerCase()
  if (!/^[a-z0-9][a-z0-9-]*(?:\.[a-z0-9-]+){2,}(?::[1-9]\d{0,4})?$/.test(host)) return null
  let origin: URL
  try {
    origin = new URL('https://' + host)
  } catch {
    return null
  }
  const site = siteHostname.trim().toLowerCase()
  const siteSuffix = site.split('.').slice(-2).join('.')
  const contentSuffix = origin.hostname.split('.').slice(-2).join('.')
  if (!siteSuffix || siteSuffix === contentSuffix) return null
  return origin.host
}

export async function loadCourseH5pPackages(
  client: SupabaseClient,
  session: Session,
  runId: string,
  signal: AbortSignal,
): Promise<H5pCatalogue> {
  const data = await withReadRetry(
    () => sessionRequestRaw(client, session, 'course_h5p_packages', { p_run_id: runId }, signal),
    { signal },
  )
  return h5pCatalogueSchema.parse(data)
}

export async function courseH5pAction(
  client: SupabaseClient,
  session: Session,
  input: {
    runId: string
    versionId: string
    action: 'publish' | 'withdraw' | 'progress'
    payload: Record<string, unknown>
  },
  signal: AbortSignal,
): Promise<void> {
  const data = await sessionRequestRaw(
    client,
    session,
    'course_h5p_action',
    {
      p_run_id: input.runId,
      p_version_id: input.versionId,
      p_action: input.action,
      p_payload: input.payload,
    },
    signal,
  )
  if (data !== true) throw new Error('h5p_action_failed')
}

export function saveCourseH5pProgress(
  client: SupabaseClient,
  session: Session,
  runId: string,
  versionId: string,
  progress: H5pProgress,
  signal: AbortSignal,
): Promise<void> {
  const payload = h5pProgressSchema.parse(progress)
  return courseH5pAction(client, session, { runId, versionId, action: 'progress', payload }, signal)
}
