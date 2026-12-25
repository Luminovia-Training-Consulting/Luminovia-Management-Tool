import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  createSseParser,
  normalizePortalEventRooms,
  resolvePortalEventsBaseUrl,
  stopPortalEvents,
  subscribePortalEvents,
  type PortalEvent,
} from '../app/lib/portal-events'
import { clearPortalQueries } from '../app/lib/query-client'
import { setActivePortalSession } from '../app/lib/scoped-rpc'

const ACTOR_A = 'ddfe2f45-f939-4da5-8e37-63d5460c059f'
const ROOM_1 = '8e3e2681-95a8-459b-8173-3ad83903e868'
const ROOM_2 = '11111111-2222-4333-8444-555555555555'

function makeClient(baseUrl = 'https://portal.example.test', token = 'jwt-secret-token'): SupabaseClient {
  return {
    supabaseUrl: baseUrl,
    auth: {
      getSession: vi.fn(async () => ({
        data: {
          session: {
            user: { id: ACTOR_A },
            access_token: token,
          } as Session,
        },
        error: null,
      })),
    },
  } as unknown as SupabaseClient
}

function makeControlledStream() {
  let controller!: ReadableStreamDefaultController<Uint8Array>
  const encoder = new TextEncoder()
  const stream = new ReadableStream<Uint8Array>({
    start(ctrl) {
      controller = ctrl
    },
  })
  return {
    stream,
    push(text: string) {
      controller.enqueue(encoder.encode(text))
    },
    close() {
      controller.close()
    },
  }
}

function makeSseResponse(stream: ReadableStream<Uint8Array>, status = 200) {
  return new Response(stream, {
    status,
    headers: { 'Content-Type': 'text/event-stream; charset=utf-8' },
  })
}

async function flushMicrotasks(turns = 6) {
  for (let i = 0; i < turns; i += 1) {
    await Promise.resolve()
  }
}

class FakeBroadcastChannel {
  static channels = new Map<string, Set<FakeBroadcastChannel>>()
  readonly name: string
  onmessage: ((event: MessageEvent<unknown>) => void) | null = null
  closed = false

  constructor(name: string) {
    this.name = name
    let peers = FakeBroadcastChannel.channels.get(name)
    if (!peers) {
      peers = new Set()
      FakeBroadcastChannel.channels.set(name, peers)
    }
    peers.add(this)
  }

  postMessage(data: unknown) {
    if (this.closed) return
    const peers = FakeBroadcastChannel.channels.get(this.name)
    if (!peers) return
    for (const peer of peers) {
      if (peer === this || peer.closed) continue
      peer.onmessage?.({ data } as MessageEvent<unknown>)
    }
  }

  close() {
    this.closed = true
    FakeBroadcastChannel.channels.get(this.name)?.delete(this)
  }

  static reset() {
    FakeBroadcastChannel.channels.clear()
  }
}

function createFakeLocks() {
  const held = new Map<string, Promise<unknown>>()
  const waiters = new Map<string, Array<() => void>>()

  const request = vi.fn(
    (name: string, options: { mode?: string; signal?: AbortSignal }, callback: () => Promise<unknown>) => {
      return new Promise<unknown>((resolve, reject) => {
        const signal = options.signal
        if (signal?.aborted) {
          reject(new DOMException('Aborted', 'AbortError'))
          return
        }
        const acquire = () => {
          if (signal?.aborted) {
            reject(new DOMException('Aborted', 'AbortError'))
            drain()
            return
          }
          const run = Promise.resolve().then(callback)
          held.set(name, run)
          run.then(
            (value) => {
              held.delete(name)
              resolve(value)
              drain()
            },
            (err) => {
              held.delete(name)
              reject(err)
              drain()
            },
          )
        }
        const drain = () => {
          if (held.has(name)) return
          const queue = waiters.get(name)
          const next = queue?.shift()
          if (next) next()
        }
        const onAbort = () => {
          const queue = waiters.get(name)
          if (queue) {
            const idx = queue.indexOf(acquire)
            if (idx !== -1) queue.splice(idx, 1)
          }
          reject(new DOMException('Aborted', 'AbortError'))
        }
        if (held.has(name)) {
          let queue = waiters.get(name)
          if (!queue) {
            queue = []
            waiters.set(name, queue)
          }
          queue.push(acquire)
          signal?.addEventListener('abort', onAbort, { once: true })
        } else {
          acquire()
        }
      })
    },
  )

  return { request, held }
}

beforeEach(() => {
  FakeBroadcastChannel.reset()
  setActivePortalSession(null)
})

afterEach(() => {
  stopPortalEvents()
  setActivePortalSession(null)
  vi.useRealTimers()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  FakeBroadcastChannel.reset()
})

describe('createSseParser', () => {
  it('handles split frames, CRLF boundaries, keepalive comments, and ignores invalid JSON or shapes', () => {
    const received: PortalEvent[] = []
    const parser = createSseParser((event) => received.push(event))

    parser.push(': keepalive\r\n\r')
    parser.push('\nevent: chat_message\r')
    parser.push('\ndata: {"kind":"chat_message",')
    parser.push(`"room_id":"${ROOM_1}","seq":1}\r\n\r\n`)
    parser.push('data: not-json\n\n')
    parser.push('data: {"missing_kind":true}\n\n')
    parser.push('data: {"kind":"notification","seq":"bad"}\n\n')
    parser.push('data: {"kind":"notification",\n')
    parser.push(`data: "user_id":"${ACTOR_A}","room_id":null,"seq":2}\n\n`)
    parser.flush()

    expect(received).toEqual([
      { kind: 'chat_message', room_id: ROOM_1, seq: 1 },
      { kind: 'notification', user_id: ACTOR_A, room_id: null, seq: 2 },
    ])
  })
})

describe('portal-events helpers', () => {
  it('deduplicates, lowercases, sorts, validates, and caps room UUIDs at 16', () => {
    const rooms = [
      ROOM_1.toUpperCase(),
      ROOM_1,
      'not-a-uuid',
      ...Array.from({ length: 20 }, (_, i) => `00000000-0000-4000-8000-${String(i).padStart(12, '0')}`),
    ]
    const normalized = normalizePortalEventRooms(rooms)
    expect(normalized).toHaveLength(16)
    expect(normalized[0]).toBe('00000000-0000-4000-8000-000000000000')
    expect(new Set(normalized).size).toBe(16)
  })

  it('resolves base URL from explicit arg, supabaseUrl, functionsUrl, and restUrl securely', () => {
    expect(resolvePortalEventsBaseUrl(makeClient('https://a.example/sub/'))).toBe('https://a.example/sub')
    expect(resolvePortalEventsBaseUrl({} as SupabaseClient, 'http://localhost:8000/')).toBe(
      'http://localhost:8000',
    )
    expect(
      resolvePortalEventsBaseUrl({
        functionsUrl: new URL('https://b.example/backend/functions/v1'),
      } as unknown as SupabaseClient),
    ).toBe('https://b.example/backend')
    expect(
      resolvePortalEventsBaseUrl({
        restUrl: 'https://c.example/rest/v1/',
      } as unknown as SupabaseClient),
    ).toBe('https://c.example')
    expect(resolvePortalEventsBaseUrl({} as SupabaseClient, 'http://insecure.example')).toBeNull()
    expect(resolvePortalEventsBaseUrl({} as SupabaseClient, 'https://user:pass@a.example')).toBeNull()
  })
})

describe('subscribePortalEvents', () => {
  it('connects with Authorization header (no token in URL), canonical rooms, and falls back when locks/channel are unavailable', async () => {
    vi.stubGlobal('BroadcastChannel', undefined)
    vi.stubGlobal('navigator', { onLine: true })
    const sse = makeControlledStream()
    const fetchMock = vi.fn<typeof fetch>(async () => makeSseResponse(sse.stream))
    vi.stubGlobal('fetch', fetchMock)

    const events: PortalEvent[] = []
    const connected: boolean[] = []
    const unsubscribe = subscribePortalEvents({
      client: makeClient('https://portal.example.test/api', 'top-secret-jwt'),
      actorId: ACTOR_A,
      roomIds: [ROOM_1.toUpperCase(), ROOM_2, ROOM_1],
      onEvent: (event) => events.push(event),
      onConnected: (state) => connected.push(state),
    })

    await flushMicrotasks()
    expect(fetchMock).toHaveBeenCalledTimes(1)
    const [url, init] = fetchMock.mock.calls[0]!
    expect(url).toBe(
      `https://portal.example.test/api/functions/v1/portal-api/events?rooms=${ROOM_2},${ROOM_1}`,
    )
    expect(String(url)).not.toContain('top-secret-jwt')
    const headers = new Headers(init?.headers)
    expect(headers.get('authorization')).toBe('Bearer top-secret-jwt')
    expect(headers.get('accept')).toBe('text/event-stream')
    expect(connected).toEqual([true])

    sse.push(`data: {"kind":"chat_message","room_id":"${ROOM_1}"}\n\n`)
    await flushMicrotasks()
    expect(events).toEqual([{ kind: 'chat_message', room_id: ROOM_1 }])

    expect(init?.signal?.aborted).toBe(false)
    unsubscribe()
    expect(init?.signal?.aborted).toBe(true)
    expect(connected).toEqual([true])
  })

  it.each([401, 403])('stops retrying immediately on HTTP %i', async (status) => {
    vi.useFakeTimers()
    vi.stubGlobal('BroadcastChannel', undefined)
    vi.stubGlobal('navigator', { onLine: true })
    const fetchMock = vi.fn<typeof fetch>(async () => new Response('denied', { status }))
    vi.stubGlobal('fetch', fetchMock)

    const connected = vi.fn()
    const unsub = subscribePortalEvents({
      client: makeClient(),
      actorId: ACTOR_A,
      onEvent: () => {},
      onConnected: connected,
    })

    await flushMicrotasks()
    expect(fetchMock).toHaveBeenCalledTimes(1)
    await vi.advanceTimersByTimeAsync(120_000)
    expect(fetchMock).toHaveBeenCalledTimes(1)
    expect(connected).not.toHaveBeenCalledWith(true)
    unsub()
  })

  it('retries with jittered backoff, resets on stop/abort, and emits resync after reconnect', async () => {
    vi.useFakeTimers()
    vi.spyOn(Math, 'random').mockReturnValue(0.5) // multiplier = 1.0 (exact base delay)
    vi.stubGlobal('BroadcastChannel', undefined)
    vi.stubGlobal('navigator', { onLine: true })

    const first = makeControlledStream()
    const second = makeControlledStream()
    const fetchMock = vi
      .fn<typeof fetch>()
      .mockResolvedValueOnce(makeSseResponse(first.stream))
      .mockResolvedValueOnce(new Response('busy', { status: 503 }))
      .mockResolvedValueOnce(new Response('busy', { status: 503 }))
      .mockResolvedValueOnce(makeSseResponse(second.stream))
    vi.stubGlobal('fetch', fetchMock)

    const events: PortalEvent[] = []
    const connected: boolean[] = []
    const unsub = subscribePortalEvents({
      client: makeClient(),
      actorId: ACTOR_A,
      onEvent: (event) => events.push(event),
      onConnected: (state) => connected.push(state),
    })

    await flushMicrotasks()
    expect(fetchMock).toHaveBeenCalledTimes(1)
    expect(connected).toEqual([true])

    // Stream closes -> reconnect scheduled in 1_000ms.
    first.close()
    await flushMicrotasks()
    expect(connected).toEqual([true, false])
    await vi.advanceTimersByTimeAsync(999)
    expect(fetchMock).toHaveBeenCalledTimes(1)
    await vi.advanceTimersByTimeAsync(1)
    await flushMicrotasks()
    expect(fetchMock).toHaveBeenCalledTimes(2)

    // 503 -> next retry in 2_000ms.
    await vi.advanceTimersByTimeAsync(1_999)
    expect(fetchMock).toHaveBeenCalledTimes(2)
    await vi.advanceTimersByTimeAsync(1)
    await flushMicrotasks()
    expect(fetchMock).toHaveBeenCalledTimes(3)

    // 503 -> next retry in 4_000ms.
    await vi.advanceTimersByTimeAsync(3_999)
    expect(fetchMock).toHaveBeenCalledTimes(3)
    await vi.advanceTimersByTimeAsync(1)
    await flushMicrotasks()
    expect(fetchMock).toHaveBeenCalledTimes(4)
    expect(connected).toEqual([true, false, true])
    expect(events).toEqual([{ kind: 'resync' }])

    // Stopping aborts cleanly and prevents future retries.
    second.close()
    unsub()
    await vi.advanceTimersByTimeAsync(60_000)
    expect(fetchMock).toHaveBeenCalledTimes(4)
  })

  it('pauses offline and hidden, then resumes on online and visibilitychange', async () => {
    vi.useFakeTimers()
    vi.stubGlobal('BroadcastChannel', undefined)
    let onLine = true
    const nav = {
      get onLine() {
        return onLine
      },
    }
    vi.stubGlobal('navigator', nav)
    const docListeners = new Map<string, Set<EventListener>>()
    const winListeners = new Map<string, Set<EventListener>>()
    const fakeDoc = {
      hidden: false,
      addEventListener: (type: string, cb: EventListener) => {
        if (!docListeners.has(type)) docListeners.set(type, new Set())
        docListeners.get(type)!.add(cb)
      },
      removeEventListener: (type: string, cb: EventListener) => docListeners.get(type)?.delete(cb),
    }
    const fakeWin = {
      addEventListener: (type: string, cb: EventListener) => {
        if (!winListeners.has(type)) winListeners.set(type, new Set())
        winListeners.get(type)!.add(cb)
      },
      removeEventListener: (type: string, cb: EventListener) => winListeners.get(type)?.delete(cb),
    }
    vi.stubGlobal('document', fakeDoc)
    vi.stubGlobal('window', fakeWin)

    const fetchMock = vi.fn<typeof fetch>(async () => makeSseResponse(makeControlledStream().stream))
    vi.stubGlobal('fetch', fetchMock)

    const unsub = subscribePortalEvents({
      client: makeClient(),
      actorId: ACTOR_A,
      onEvent: () => {},
    })
    await flushMicrotasks()
    expect(fetchMock).toHaveBeenCalledTimes(1)

    // Go offline -> pauses stream.
    onLine = false
    for (const cb of winListeners.get('offline') ?? []) cb(new Event('offline'))
    await flushMicrotasks()
    await vi.advanceTimersByTimeAsync(30_000)
    expect(fetchMock).toHaveBeenCalledTimes(1)

    // Back online while visible -> resumes.
    onLine = true
    for (const cb of winListeners.get('online') ?? []) cb(new Event('online'))
    await flushMicrotasks()
    expect(fetchMock).toHaveBeenCalledTimes(2)

    // Hide tab -> pauses; unhide -> resumes.
    fakeDoc.hidden = true
    for (const cb of docListeners.get('visibilitychange') ?? []) cb(new Event('visibilitychange'))
    await flushMicrotasks()
    await vi.advanceTimersByTimeAsync(30_000)
    expect(fetchMock).toHaveBeenCalledTimes(2)

    fakeDoc.hidden = false
    for (const cb of docListeners.get('visibilitychange') ?? []) cb(new Event('visibilitychange'))
    await flushMicrotasks()
    expect(fetchMock).toHaveBeenCalledTimes(3)

    unsub()
  })

  it('aggregates follower rooms on the leader tab and relays SSE events and connected state over BroadcastChannel', async () => {
    vi.useFakeTimers()
    vi.stubGlobal('BroadcastChannel', FakeBroadcastChannel)
    const locks = createFakeLocks()
    vi.stubGlobal('navigator', { onLine: true, locks })

    const s1 = makeControlledStream()
    const s2 = makeControlledStream()
    const fetchMock = vi
      .fn<typeof fetch>()
      .mockResolvedValueOnce(makeSseResponse(s1.stream))
      .mockResolvedValueOnce(makeSseResponse(s2.stream))
    vi.stubGlobal('fetch', fetchMock)

    const leaderEvents: PortalEvent[] = []
    const leaderConnected: boolean[] = []
    const unsub = subscribePortalEvents({
      client: makeClient('https://portal.example.test'),
      actorId: ACTOR_A,
      roomIds: [ROOM_1],
      onEvent: (event) => leaderEvents.push(event),
      onConnected: (state) => leaderConnected.push(state),
    })

    await flushMicrotasks()
    expect(locks.request).toHaveBeenCalledWith(
      `luminovia-sse-leader:${ACTOR_A}`,
      expect.objectContaining({ mode: 'exclusive' }),
      expect.any(Function),
    )
    expect(fetchMock).toHaveBeenCalledTimes(1)
    expect(fetchMock.mock.calls[0]![0]).toBe(
      `https://portal.example.test/functions/v1/portal-api/events?rooms=${ROOM_1}`,
    )

    // Simulated follower tab attaches to the same BroadcastChannel.
    const follower = new FakeBroadcastChannel(`luminovia-portal-events-v1:${ACTOR_A}`)
    const followerMessages: unknown[] = []
    follower.onmessage = (event) => followerMessages.push(event.data)

    follower.postMessage({ type: 'rooms', tabId: 'follower-tab-1', rooms: [ROOM_2] })
    await vi.advanceTimersByTimeAsync(60)
    await flushMicrotasks()

    expect(fetchMock).toHaveBeenCalledTimes(2)
    expect(fetchMock.mock.calls[1]![0]).toBe(
      `https://portal.example.test/functions/v1/portal-api/events?rooms=${ROOM_2},${ROOM_1}`,
    )

    s2.push(`data: {"kind":"notification","user_id":"${ACTOR_A}","seq":7}\n\n`)
    await flushMicrotasks()

    expect(leaderEvents).toEqual([{ kind: 'notification', user_id: ACTOR_A, seq: 7 }])
    expect(followerMessages).toContainEqual(
      expect.objectContaining({
        type: 'event',
        event: { kind: 'notification', user_id: ACTOR_A, seq: 7 },
      }),
    )
    expect(followerMessages).toContainEqual(expect.objectContaining({ type: 'connected', connected: true }))

    // clearPortalQueries() triggers registered stopPortalEvents() hook.
    clearPortalQueries()
    await flushMicrotasks()
    expect(leaderConnected.at(-1)).toBe(false)
    expect(locks.held.size).toBe(0)

    follower.close()
    unsub()
  })

  it('prevents a follower from opening a duplicate SSE fetch and closes everything on stopPortalEvents()', async () => {
    vi.stubGlobal('BroadcastChannel', FakeBroadcastChannel)
    const locks = createFakeLocks()
    vi.stubGlobal('navigator', { onLine: true, locks })

    // Simulate another tab already holding the exclusive lock.
    let releaseOther!: () => void
    const otherLeader = new FakeBroadcastChannel(`luminovia-portal-events-v1:${ACTOR_A}`)
    const leaderReceived: unknown[] = []
    otherLeader.onmessage = (event) => leaderReceived.push(event.data)
    void locks.request(`luminovia-sse-leader:${ACTOR_A}`, { mode: 'exclusive' }, async () => {
      await new Promise<void>((resolve) => {
        releaseOther = resolve
      })
    })
    await flushMicrotasks()

    const fetchMock = vi.fn<typeof fetch>()
    vi.stubGlobal('fetch', fetchMock)

    const events: PortalEvent[] = []
    const connected: boolean[] = []
    const unsub = subscribePortalEvents({
      client: makeClient('https://portal.example.test'),
      actorId: ACTOR_A,
      roomIds: [ROOM_1],
      onEvent: (event) => events.push(event),
      onConnected: (state) => connected.push(state),
    })
    await flushMicrotasks()

    // Follower announces its room, never opens a duplicate fetch.
    expect(fetchMock).not.toHaveBeenCalled()
    otherLeader.postMessage({ type: 'leader', tabId: 'other-leader', connected: true })
    await flushMicrotasks()
    expect(connected).toEqual([true])
    expect(leaderReceived).toContainEqual(expect.objectContaining({ type: 'rooms', rooms: [ROOM_1] }))

    // Leader relays an event to follower.
    otherLeader.postMessage({
      type: 'event',
      tabId: 'other-leader',
      event: { kind: 'chat_message', room_id: ROOM_1 },
    })
    expect(events).toEqual([{ kind: 'chat_message', room_id: ROOM_1 }])

    // Direct stopPortalEvents() clears subscriber state and notifies disconnect.
    stopPortalEvents()
    expect(connected).toEqual([true, false])

    // Clean up external lock holder.
    releaseOther()
    otherLeader.close()
    unsub()
  })
})
