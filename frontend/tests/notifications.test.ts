import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { expect, it, vi } from 'vitest'
import {
  appendNotifications,
  notificationGroups,
  notificationZone,
  readNotifications,
} from '../app/lib/notifications'

const session = { user: { id: 'alice' }, access_token: 'test' } as Session
const signal = new AbortController().signal
const as_of = '2026-03-29T22:30:00Z'
const item = (n: number) => ({
  id: '15429a11-4765-4e84-b9ac-' + String(100 - n).padStart(12, '0'),
  created_at: '2026-03-28T23:10:00.123456Z',
  read_at: null,
  title: 'Neuer Auftrag',
})
const response = {
  items: Array.from({ length: 40 }, (_, i) => item(i)),
  unread_count: 70,
  as_of,
  quiet_active: true,
  attention_count: 2,
}

function mock(data: unknown, status = 200) {
  const getSession = vi.fn(async () => ({ data: { session } }))
  const abortSignal = vi.fn(async () => ({ data, status, error: status === 200 ? null : { code: 'denied' } }))
  const setHeader = vi.fn(() => ({ abortSignal }))
  const rpc = vi.fn(() => ({ setHeader }))
  const client = { rpc, auth: { getSession } } as unknown as SupabaseClient
  return { client, getSession, rpc, setHeader, abortSignal }
}

it('reads only the actor inbox with exact timestamp and UUID continuation, preserving newer duplicates', async () => {
  const first = mock(response)
  const page = await readNotifications(first.client, session, signal, true)
  expect(first.rpc).toHaveBeenCalledWith('notification_inbox', {
    p_before_at: null,
    p_before_id: null,
    p_unread_only: true,
    p_limit: 40,
  })
  expect(first.setHeader).toHaveBeenCalledWith('Authorization', 'Bearer test')
  expect(first.abortSignal).toHaveBeenCalledWith(signal)
  expect(first.rpc).toHaveBeenCalledTimes(1)
  expect(page.more).toBe(true)
  const next = mock({
    ...response,
    items: [
      { ...item(39), title: 'Stale' },
      { ...item(40), href: 'https://example.org' },
    ],
  })
  const result = await readNotifications(next.client, session, signal, true, page)
  expect(next.rpc).toHaveBeenCalledWith('notification_inbox', {
    p_before_at: item(39).created_at,
    p_before_id: item(39).id,
    p_unread_only: true,
    p_limit: 40,
  })
  expect(result.items).toHaveLength(41)
  expect(result.items[39]?.title).toBe('Neuer Auftrag')
  expect(result.items[40]).not.toHaveProperty('href')
  expect(result.more).toBe(false)
})

it('rejects repeated pages, invalid attention totals, mixed filters and read items in unread mode', () => {
  const previous = appendNotifications(response, true)
  expect(() => appendNotifications(response, true, previous)).toThrow()
  expect(() => appendNotifications(response, false, previous)).toThrow()
  expect(() => appendNotifications({ ...response, attention_count: 71 }, false)).toThrow()
  expect(() => appendNotifications({ ...response, quiet_active: false }, false)).toThrow()
  expect(() => appendNotifications({ ...response, items: [{ ...item(0), read_at: as_of }] }, true)).toThrow()
})

it('rejects session changes during the read, revoked access, and cancelled reads', async () => {
  const ctx = mock(response)
  ctx.getSession
    .mockResolvedValueOnce({ data: { session } })
    .mockResolvedValueOnce({ data: { session: { ...session, access_token: 'changed' } } })
  await expect(readNotifications(ctx.client, session, signal, false)).rejects.toThrow('session_changed')
  await expect(readNotifications(mock(null, 403).client, session, signal, false)).rejects.toThrow(
    'inbox_denied',
  )
  const aborted = mock(response)
  await expect(readNotifications(aborted.client, session, AbortSignal.abort(), false)).rejects.toThrow()
  expect(aborted.rpc).not.toHaveBeenCalled()
})

it('groups in the profile zone at the server snapshot across short and long local days', () => {
  const list = [
    { ...item(1), created_at: as_of },
    item(2),
    { ...item(3), created_at: '2026-03-28T22:59:59Z' },
  ]
  expect(notificationGroups(list, as_of, 'Europe/Berlin').map((group) => group.label)).toEqual([
    'Heute',
    'Gestern',
    'Älter',
  ])
  expect(notificationGroups(list, as_of, 'UTC').map((group) => group.rows.length)).toEqual([1, 2])
  const prior = { ...item(4), created_at: '2026-10-24T22:01:00Z' }
  expect(notificationGroups([prior], '2026-10-25T23:10:00Z', 'Europe/Berlin')[0]?.label).toBe('Gestern')
  expect(notificationZone('bad/zone')).toBe('Europe/Berlin')
})
