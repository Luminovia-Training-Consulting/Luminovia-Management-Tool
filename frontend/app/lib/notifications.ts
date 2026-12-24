import type { Session, SupabaseClient } from '@supabase/supabase-js'
import type { MarkNotificationsInput, NotificationInboxInput } from '../../shared/generated/rust'
import { z } from 'zod'
import { inboxPageSchema } from '../../shared/settings/schema'
import { assertCurrent } from './portal-setup'
import { getDateTimeFormatter } from './format-cache'
import { isTransientReadError, withReadRetry } from './read-retry'

export type { MarkNotificationsInput, NotificationInboxInput }

const limit = 40
// Keep title-only legacy notifications, but never render a destination rejected by the shared contract.
const sharedItem = inboxPageSchema.shape.items.element
const notice = sharedItem
  .extend({ kind: sharedItem.shape.kind.optional(), href: sharedItem.shape.href.optional().catch(undefined) })
  .transform(({ href, ...row }) => (href ? { ...row, href } : row))
const count = z.number().int().nonnegative()
const page = z
  .object({
    items: z.array(notice).max(limit),
    as_of: inboxPageSchema.shape.as_of,
    unread_count: count,
    quiet_active: z.boolean().optional(),
    attention_count: count.optional(),
  })
  .refine((value) =>
    value.quiet_active
      ? value.attention_count !== undefined && value.attention_count <= value.unread_count
      : value.attention_count === undefined,
  )

export type NotificationItem = z.infer<typeof notice>
export type Inbox = z.infer<typeof page> & { more: boolean; unreadOnly: boolean }

export function appendNotifications(data: unknown, unreadOnly: boolean, previous?: Inbox): Inbox {
  const result = page.parse(data)
  if (previous && (!previous.more || previous.unreadOnly !== unreadOnly)) throw new Error('inbox_cursor')
  const rows = new Map(previous?.items.map((item) => [item.id, item]))
  for (const item of result.items) {
    if (unreadOnly && item.read_at !== null) throw new Error('inbox_filter')
    if (!rows.has(item.id)) rows.set(item.id, item)
  }
  if (result.items.length === limit && rows.size === (previous?.items.length ?? 0))
    throw new Error('inbox_cursor')
  return { ...result, items: [...rows.values()], more: result.items.length === limit, unreadOnly }
}

// The server derives actor, edition and per-resource visibility from the session.
// There is no staff-only permission and no client-supplied recipient.
export async function readNotifications(
  client: SupabaseClient,
  session: Session,
  signal: AbortSignal,
  unreadOnly: boolean,
  previous?: Inbox,
) {
  signal.throwIfAborted()
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const cursor = previous?.items.at(-1)
  let data: unknown
  try {
    data = await withReadRetry(
      async () => {
        const result = await client
          .rpc('notification_inbox', {
            p_limit: limit,
            p_unread_only: unreadOnly,
            p_before_at: cursor?.created_at ?? null,
            p_before_id: cursor?.id ?? null,
          })
          .setHeader('Authorization', 'Bearer ' + session.access_token)
          .abortSignal(signal)
        signal.throwIfAborted()
        if (result.status === 401 || result.status === 403 || result.error?.code === '42501') {
          throw new Error('inbox_denied')
        }
        if (result.error) {
          if (isTransientReadError(result.error, result.status)) {
            throw Object.assign(result.error, { status: result.status })
          }
          throw new Error('inbox_read')
        }
        return result.data
      },
      { signal },
    )
  } catch (error) {
    signal.throwIfAborted()
    if (error instanceof Error && (error.message === 'inbox_denied' || error.message === 'inbox_read')) {
      throw error
    }
    throw new Error('inbox_read', { cause: error })
  }
  await assertCurrent(client, session)
  signal.throwIfAborted()
  return appendNotifications(data, unreadOnly, previous)
}

export function notificationZone(zone?: string | null) {
  if (zone) {
    try {
      return getDateTimeFormatter('de', { timeZone: zone }).resolvedOptions().timeZone
    } catch {
      /* Older profiles may carry an unavailable IANA zone. */
    }
  }
  return 'Europe/Berlin'
}

export function notificationGroups(items: readonly NotificationItem[], asOf: string, timeZone: string) {
  const day = getDateTimeFormatter('sv-SE', { timeZone, dateStyle: 'short' })
  const stamp = getDateTimeFormatter('de-DE', { timeZone, dateStyle: 'medium', timeStyle: 'short' })
  const today = day.format(new Date(asOf))
  // Subtract a calendar day from the local date, including 23/25-hour days.
  const prior = new Date(today + 'T00:00:00Z')
  prior.setUTCDate(prior.getUTCDate() - 1)
  const yesterday = prior.toISOString().slice(0, 10)
  const groups = ['Heute', 'Gestern', 'Älter'].map((label) => ({
    label,
    rows: [] as { item: NotificationItem; time: string }[],
  }))
  for (const item of items) {
    const date = new Date(item.created_at)
    const key = day.format(date)
    const index = key === today ? 0 : key === yesterday ? 1 : 2
    groups[index]!.rows.push({ item, time: stamp.format(date) })
  }
  return groups.filter((group) => group.rows.length)
}
