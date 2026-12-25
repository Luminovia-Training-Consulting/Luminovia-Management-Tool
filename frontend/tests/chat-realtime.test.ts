import type { SupabaseClient } from '@supabase/supabase-js'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import type { PortalEvent, SubscribePortalEventsOptions } from '../app/lib/portal-events'

const mocks = vi.hoisted(() => ({
  subscribePortalEvents: vi.fn<(options: SubscribePortalEventsOptions) => () => void>(),
}))

vi.mock('../app/lib/portal-events', () => ({
  subscribePortalEvents: mocks.subscribePortalEvents,
}))

import { watchChat } from '../app/lib/chat-realtime'

const room = '8e3e2681-95a8-459b-8173-3ad83903e868'
const otherRoom = '11111111-2222-4333-8444-555555555555'
const actor = 'ddfe2f45-f939-4da5-8e37-63d5460c059f'
const otherActor = '99999999-8888-4777-8666-555555555555'

beforeEach(() => {
  vi.clearAllMocks()
})

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

function setupWatch() {
  vi.useFakeTimers()
  let captured!: SubscribePortalEventsOptions
  const unsubscribe = vi.fn()
  mocks.subscribePortalEvents.mockImplementationOnce((options) => {
    captured = options
    return unsubscribe
  })
  const client = {} as SupabaseClient
  const events = { connected: vi.fn(), refresh: vi.fn(async () => {}), revoke: vi.fn() }
  const stop = watchChat(client, actor, room, events)
  expect(captured.actorId).toBe(actor)
  expect(captured.roomIds).toEqual([room])
  return {
    events,
    stop,
    unsubscribe,
    emit(event: PortalEvent) {
      captured.onEvent(event)
    },
    setConnected(ready: boolean) {
      captured.onConnected?.(ready)
    },
  }
}

it('coalesces room SSE events, ignores unrelated rooms/bodies, and revalidates after reconnect', async () => {
  const { events, setConnected, emit, stop } = setupWatch()
  setConnected(true)
  expect(events.connected).toHaveBeenLastCalledWith(true)

  emit({ kind: 'chat_message', room_id: otherRoom })
  await vi.advanceTimersByTimeAsync(200)
  expect(events.refresh).not.toHaveBeenCalled()

  emit({ kind: 'chat_message', room_id: room.toUpperCase() })
  emit({ kind: 'chat_member', room_id: room })
  await vi.advanceTimersByTimeAsync(150)
  expect(events.refresh).toHaveBeenCalledExactlyOnceWith()

  setConnected(false)
  expect(events.connected).toHaveBeenLastCalledWith(false)
  setConnected(true)
  await vi.advanceTimersByTimeAsync(150)
  expect(events.refresh).toHaveBeenCalledTimes(2)

  emit({ kind: 'resync' })
  await vi.advanceTimersByTimeAsync(150)
  expect(events.refresh).toHaveBeenCalledTimes(3)
  stop()
})

it('revokes immediately on matching chat_revoked, ignores other actors/rooms, and cancels pending invalidations', async () => {
  const { events, setConnected, emit, unsubscribe, stop } = setupWatch()
  setConnected(true)

  emit({ kind: 'chat_revoked', room_id: room, user_id: otherActor })
  emit({ kind: 'chat_revoked', room_id: otherRoom, user_id: actor })
  expect(events.revoke).not.toHaveBeenCalled()
  expect(unsubscribe).not.toHaveBeenCalled()

  emit({ kind: 'chat_message', room_id: room })
  emit({ kind: 'chat_revoked', room_id: room, user_id: actor })
  expect(events.revoke).toHaveBeenCalledOnce()
  expect(unsubscribe).toHaveBeenCalledOnce()

  emit({ kind: 'chat_message', room_id: room })
  stop()
  await vi.runAllTimersAsync()
  expect(events.refresh).not.toHaveBeenCalled()
  expect(unsubscribe).toHaveBeenCalledOnce()
})

it('serializes invalidations and delivers the trailing event after an in-flight refresh', async () => {
  const { events, setConnected, emit, stop } = setupWatch()
  setConnected(true)
  let finish!: () => void
  events.refresh.mockImplementationOnce(
    () =>
      new Promise<void>((resolve) => {
        finish = resolve
      }),
  )
  emit({ kind: 'chat_message', room_id: room })
  await vi.advanceTimersByTimeAsync(150)
  emit({ kind: 'chat_message', room_id: room })
  await vi.advanceTimersByTimeAsync(300)
  expect(events.refresh).toHaveBeenCalledOnce()
  finish()
  await vi.advanceTimersByTimeAsync(151)
  expect(events.refresh).toHaveBeenCalledTimes(2)
  stop()
})

it('runs a visibility-aware 30s fallback poll only while disconnected', async () => {
  const docListeners = new Map<string, Set<EventListener>>()
  const fakeDoc = {
    hidden: false,
    addEventListener: (type: string, cb: EventListener) => {
      if (!docListeners.has(type)) docListeners.set(type, new Set())
      docListeners.get(type)!.add(cb)
    },
    removeEventListener: (type: string, cb: EventListener) => docListeners.get(type)?.delete(cb),
  }
  vi.stubGlobal('document', fakeDoc)
  vi.stubGlobal('navigator', { onLine: true })

  const { events, setConnected, stop } = setupWatch()

  // Disconnected initially -> polls at 30s.
  await vi.advanceTimersByTimeAsync(29_999)
  expect(events.refresh).not.toHaveBeenCalled()
  await vi.advanceTimersByTimeAsync(1)
  expect(events.refresh).toHaveBeenCalledTimes(1)

  // Hidden tab pauses fallback polling.
  fakeDoc.hidden = true
  for (const cb of docListeners.get('visibilitychange') ?? []) cb(new Event('visibilitychange'))
  await vi.advanceTimersByTimeAsync(60_000)
  expect(events.refresh).toHaveBeenCalledTimes(1)

  // Visible again while disconnected resumes fallback polling.
  fakeDoc.hidden = false
  for (const cb of docListeners.get('visibilitychange') ?? []) cb(new Event('visibilitychange'))
  await vi.advanceTimersByTimeAsync(30_000)
  expect(events.refresh).toHaveBeenCalledTimes(2)

  // Connected stops fallback polling.
  setConnected(true)
  await vi.advanceTimersByTimeAsync(60_000)
  expect(events.refresh).toHaveBeenCalledTimes(2)

  // Disconnected again restarts fallback polling; stop() halts it.
  setConnected(false)
  stop()
  await vi.advanceTimersByTimeAsync(60_000)
  expect(events.refresh).toHaveBeenCalledTimes(2)
})
