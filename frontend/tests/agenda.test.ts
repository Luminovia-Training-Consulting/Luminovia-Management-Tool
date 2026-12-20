import { expect, it, vi } from 'vitest'
import type { SupabaseClient } from '@supabase/supabase-js'
import { windowRows, localDay } from '../app/lib/agenda'
const actor = '86027c97-4536-4518-878d-37aaf37a3c30'
const start = new Date('2026-03-29T12:00:00Z')
const row = {
  id: actor,
  user_id: actor,
  title: 'Termin',
  description: '',
  starts_at: start.toISOString(),
  ends_at: '2026-03-29T13:00:00Z',
}
const read = (rpc: unknown) =>
  windowRows(
    { rpc } as SupabaseClient,
    actor,
    'personal',
    start,
    localDay(start, 1),
    new AbortController().signal,
  )
const response = (items: unknown[], has_more = false) => ({
  abortSignal: async () => ({ data: { items, has_more } }),
})
it('uses local calendar days at daylight transitions', () => {
  expect(localDay(start, 1).getHours()).toBe(0)
  expect(localDay(start, 1).getDate()).toBe(30)
})
it('passes stable cursors and does not repeat rows', async () => {
  const rpc = vi
    .fn()
    .mockReturnValueOnce(response([row], true))
    .mockReturnValue(response([]))
  expect(await read(rpc)).toHaveLength(1)
  expect(rpc.mock.calls[1]?.[1]).toMatchObject({
    p_actor: actor,
    p_after_at: row.starts_at,
    p_after_id: row.id,
  })
})
it('rejects actor mismatches, duplicates and stalled cursors', async () => {
  await expect(
    read(() => response([{ ...row, user_id: 'f0b22d52-44fb-4385-8e06-da7510b78647' }])),
  ).rejects.toThrow()
  await expect(read(() => response([row], true))).rejects.toThrow()
  await expect(read(() => response([], true))).rejects.toThrow()
})
