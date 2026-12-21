import { z } from 'zod'
import type { ScopedRpc } from './scoped-rpc'
import type { Inbox } from './notifications'
import { appealReason } from './job-appeals'
export type NotificationAction =
  | { action: 'mark'; id: string }
  | { action: 'read-all' | 'refresh' }
  | { action: 'appeal'; id: string; reason: string }
const count = z.int().nonnegative()
export async function notificationAction(
  rpc: ScopedRpc,
  current: Inbox,
  internal: boolean,
  input: NotificationAction,
) {
  switch (input.action) {
    case 'refresh':
      return count.parse(await rpc('refresh_my_notifications', {}))
    case 'read-all':
      if (!current.unread_count) throw new Error('empty')
      return count.parse(
        await rpc('mark_notifications', { p_ids: null, p_all_before: current.as_of, p_read: true }),
      )
  }
  const row = current.items.find((item) => item.id === input.id)
  if (!row) throw new Error('conflict')
  if (input.action === 'mark')
    return count.parse(
      await rpc('mark_notifications', { p_ids: [row.id], p_all_before: null, p_read: !row.read_at }),
    )
  if (!internal || row.appeal_status !== 'available' || !row.appeal_claim_id) throw new Error('conflict')
  await rpc('submit_assignment_removal_appeal', {
    p_claim_id: row.appeal_claim_id,
    p_reason: appealReason.parse(input.reason),
  })
  return 1
}
