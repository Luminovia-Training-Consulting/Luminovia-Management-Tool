import type { SupabaseClient } from '@supabase/supabase-js'
import { afterEach, it, vi, expect } from 'vitest'
import { watchChat } from '../app/lib/chat-realtime'
const room = '8e3e2681-95a8-459b-8173-3ad83903e868'
const actor = 'ddfe2f45-f939-4da5-8e37-63d5460c059f'
afterEach(() => {
  vi.useRealTimers()
})

function subscription() {
  vi.useFakeTimers()
  const handlers: Record<string, (payload: { new: Record<string, string> }) => void> = {}
  let status!: (status: string) => void
  const channel = {
    on(
      _event: string,
      details: { event: string; filter: string; table: string },
      callback: (typeof handlers)[string],
    ) {
      expect(details.filter).toBe(details.table === 'messages' ? 'room_id=eq.' + room : 'user_id=eq.' + actor)
      handlers[details.event + details.table] = callback
      return this
    },
    subscribe(callback: typeof status) {
      status = callback
    },
  }
  const removeChannel = vi.fn()
  const client = { channel: vi.fn(() => channel), removeChannel } as unknown as SupabaseClient
  const events = { connected: vi.fn(), refresh: vi.fn(async () => {}), revoke: vi.fn() }
  const stop = watchChat(client, actor, room, events)
  return {
    events,
    stop,
    status,
    removeChannel,
    insert: handlers.INSERTmessages!,
    update: handlers.UPDATEmessages!,
    membership: handlers.UPDATEchat_members!,
  }
}

it('coalesces room events, disregards event bodies and revalidates after reconnect', async () => {
  const { events, status, insert, update, stop } = subscription()
  status('SUBSCRIBED')
  insert({ new: { body: 'never authoritative' } })
  update({ new: {} })
  await vi.advanceTimersByTimeAsync(150)
  expect(events.refresh).toHaveBeenCalledExactlyOnceWith()
  status('CHANNEL_ERROR')
  expect(events.connected).toHaveBeenLastCalledWith(false)
  status('SUBSCRIBED')
  await vi.advanceTimersByTimeAsync(150)
  expect(events.refresh).toHaveBeenCalledTimes(2)
  stop()
})

it('removes membership data immediately and cancels outstanding invalidations', async () => {
  const { events, status, insert, membership, removeChannel, stop } = subscription()
  status('SUBSCRIBED')
  membership({ new: { room_id: room, removed_at: '2026-03-16T08:00:00Z' } })
  expect(events.revoke).toHaveBeenCalledOnce()
  insert({ new: {} })
  stop()
  await vi.runAllTimersAsync()
  expect(events.refresh).not.toHaveBeenCalled()
  expect(removeChannel).toHaveBeenCalledOnce()
})

it('serializes invalidations and delivers the trailing event after an in-flight refresh', async () => {
  const { events, insert, stop } = subscription()
  let finish!: () => void
  events.refresh.mockImplementationOnce(
    () =>
      new Promise<void>((resolve) => {
        finish = resolve
      }),
  )
  insert({ new: {} })
  await vi.advanceTimersByTimeAsync(150)
  insert({ new: {} })
  await vi.advanceTimersByTimeAsync(300)
  expect(events.refresh).toHaveBeenCalledOnce()
  finish()
  await vi.advanceTimersByTimeAsync(151)
  expect(events.refresh).toHaveBeenCalledTimes(2)
  stop()
})
