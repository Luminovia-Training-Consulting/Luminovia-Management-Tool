import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { assertCurrent } from './portal-setup'
import { ensureProgress, type DocumentCursor } from './profile'
import { withReadRetry } from './read-retry'

const instant = z.iso.datetime({ offset: true })
const proof = z.object({
  version_id: z.uuid(),
  document_id: z.uuid(),
  name: z.string(),
  sha256: z.string().regex(/^[0-9a-f]{64}$/),
  created_at: instant,
})
export const reviewSchema = z.object({
  user_id: z.uuid(),
  topic_id: z.uuid(),
  version: z.number().int().nonnegative(),
  verified: z.boolean(),
  valid_until: instant.nullable(),
  evidence: proof.extend({ id: z.uuid() }).nullable(),
})
const certificates = z.object({
  items: z.array(proof.extend({ version: z.number().int().positive() })).max(20),
  has_more: z.boolean(),
  next_cursor: z.object({ at: instant, id: z.uuid() }).nullable(),
})
export type Review = z.infer<typeof reviewSchema>
export type Certificate = z.infer<typeof certificates>['items'][number]

type EvidenceRpcName = Extract<
  import('./scoped-rpc').NativeRpcName,
  'qualification_review' | 'own_qualification_certificates' | 'save_qualification_evidence'
>
export function evidenceApi(client: SupabaseClient, session: Session, signal: AbortSignal) {
  const actor = session.user.id
  async function rpc<K extends EvidenceRpcName>(
    name: K,
    params: import('./scoped-rpc').NativeRpcArgs<K>,
    retryRead = false,
  ) {
    const run = async () => {
      signal.throwIfAborted()
      const { data, error, status } = await client
        .rpc(name, params)
        .setHeader('Authorization', 'Bearer ' + session.access_token)
        .abortSignal(signal)
      signal.throwIfAborted()
      if (error) {
        throw typeof error === 'object' && error !== null && status !== undefined
          ? Object.assign(error, { status })
          : error
      }
      return data
    }
    return retryRead ? withReadRetry(run, { signal }) : run()
  }
  function review(data: unknown, topic: string) {
    const row = reviewSchema.parse(data)
    if (row.user_id !== actor || row.topic_id !== topic) throw new Error('profile_actor')
    return row
  }
  return {
    async read(topic: string) {
      return review(
        await rpc('qualification_review', { p_user_id: actor, p_topic_id: z.uuid().parse(topic) }, true),
        topic,
      )
    },
    async list(cursor?: DocumentCursor) {
      const page = certificates.parse(
        await rpc(
          'own_qualification_certificates',
          {
            p_search: '',
            p_limit: 20,
            p_before_at: cursor?.at ?? null,
            p_before_id: cursor?.id ?? null,
          },
          true,
        ),
      )
      let last = cursor
      for (const row of page.items) {
        const next = { at: row.created_at, id: row.version_id }
        ensureProgress(last, next)
        last = next
      }
      if (
        page.has_more !== !!page.next_cursor ||
        (page.next_cursor &&
          (!page.items.length || last?.id !== page.next_cursor.id || last.at !== page.next_cursor.at))
      )
        throw new Error('profile_cursor')
      return page
    },
    async save(current: Review, file: Certificate | null, request: string) {
      if (current.user_id !== actor || (!file && !current.evidence)) throw new Error('profile_actor')
      await assertCurrent(client, session)
      const row = review(
        await rpc('save_qualification_evidence', {
          p_topic_id: current.topic_id,
          p_version_id: file?.version_id ?? null,
          p_expected_version: current.version,
          p_request_id: z.uuid().parse(request),
        }),
        current.topic_id,
      )
      await assertCurrent(client, session)
      signal.throwIfAborted()
      if (
        row.version !== current.version + 1 ||
        (file
          ? row.evidence?.version_id !== file.version_id ||
            row.evidence.document_id !== file.document_id ||
            row.evidence.sha256 !== file.sha256
          : row.evidence !== null)
      )
        throw new Error('profile_unconfirmed')
      return row
    },
  }
}
