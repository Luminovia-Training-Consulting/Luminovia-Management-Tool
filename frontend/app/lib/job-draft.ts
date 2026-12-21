import { z } from 'zod'
import type { ScopedRpc } from './scoped-rpc'
import type { Retry } from './request-key'
import { courseOfferPublicationPreviewSchema } from '../../shared/courses/course-building-block-schema'
export async function inspectDraft(rpc: ScopedRpc, jobId: string, published: boolean) {
  const id = z.uuid().parse(jobId)
  if (published) {
    const current = z
      .object({
        version: z.int().positive(),
        can_manage: z.boolean(),
        claims: z.array(z.unknown()),
        confirmed_count: z.int().nonnegative().optional(),
      })
      .parse(await rpc('job_lifecycle', { p_job_id: id }))
    return {
      id,
      published,
      version: current.version,
      ready: current.can_manage && !current.claims.length && !current.confirmed_count,
    }
  }
  const preview = courseOfferPublicationPreviewSchema.parse(
    await rpc('course_offer_publication_preview', { p_job_id: id }),
  )
  return { id, published, version: preview.version, ready: preview.ready, preview }
}
export async function changeDraft(
  rpc: ScopedRpc,
  current: Awaited<ReturnType<typeof inspectDraft>>,
  key: Retry,
) {
  if (!current.ready) throw new Error('denied')
  const args = {
    p_job_id: current.id,
    p_action: current.published ? 'draft' : 'published',
    p_expected_version: current.version,
    p_payload: {},
  }
  const receipt = await rpc('manage_job_offer', { ...args, p_request_id: key(args) })
  if (receipt !== current.id) throw new Error('stale')
}
