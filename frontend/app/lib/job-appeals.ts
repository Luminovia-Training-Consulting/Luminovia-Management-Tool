import { z } from 'zod'
import type { ScopedRpc } from './scoped-rpc'
const appeal = z.object({
  claim_id: z.uuid(),
  job_id: z.uuid(),
  title: z.string(),
  display_name: z.string(),
  removal_reason: z.string().nullable(),
  reason: z.string(),
  created_at: z.iso.datetime({ offset: true }),
  decision: z.boolean().nullable(),
  decision_reason: z.string().nullable(),
})
export type Appeal = z.infer<typeof appeal>
export type AppealList = { items: Appeal[]; pending: boolean; more: boolean }
export async function readAppeals(
  rpc: ScopedRpc,
  pending: boolean,
  previous?: AppealList,
): Promise<AppealList> {
  if (previous && (!previous.more || previous.pending !== pending)) throw new Error('conflict')
  const cursor = previous?.items.at(-1)
  const rows = z
    .array(appeal)
    .max(30)
    .parse(
      await rpc('assignment_removal_appeals', {
        p_pending: pending,
        p_before_at: cursor?.created_at ?? null,
        p_before_id: cursor?.claim_id ?? null,
      }),
    )
  const items = [...(previous?.items ?? []), ...rows]
  if (
    new Set(items.map((item) => item.claim_id)).size !== items.length ||
    (pending && rows.some((item) => item.decision !== null))
  )
    throw new Error('conflict')
  return { items, pending, more: rows.length === 30 }
}
export const appealReason = z.string().trim().min(5).max(1000)
export async function reviewAppeal(
  rpc: ScopedRpc,
  page: AppealList,
  id: string,
  approve: boolean,
  reason: string,
) {
  if (!page.items.some((item) => item.claim_id === id && item.decision === null)) throw new Error('conflict')
  await rpc('review_assignment_removal_appeal', {
    p_claim_id: id,
    p_approve: approve,
    p_reason: appealReason.parse(reason),
  })
}
