import type { SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { registerPortalCacheClearHook } from './query-client'
import { safeRandomUuid } from './random-uuid'
import { getActivePortalSession } from './scoped-rpc'

export const portalEventSchema = z.object({
  kind: z.string(),
  room_id: z.string().nullable().optional(),
  user_id: z.string().nullable().optional(),
  seq: z.number().optional(),
})

export type PortalEvent = z.infer<typeof portalEventSchema>

export interface SubscribePortalEventsOptions {
  client: SupabaseClient
  actorId: string
  roomIds?: readonly string[]
  baseUrl?: string
  getAccessToken?: () => Promise<string | null>
  onEvent: (event: PortalEvent) => void
  onConnected?: (connected: boolean) => void
}

const MAX_ROOMS = 16
const RECONNECT_DELAYS_MS = [1_000, 2_000, 4_000, 8_000, 30_000] as const
const STABLE_CONNECTION_RESET_MS = 5_000
const ROOM_RECONNECT_DEBOUNCE_MS = 50
const LEADER_LOCK_PREFIX = 'luminovia-sse-leader:'
const CHANNEL_PREFIX = 'luminovia-portal-events-v1:'
const LOCAL_HOSTS = new Set(['localhost', '127.0.0.1', '[::1]'])
const uuidSchema = z.uuid()

const channelMessageSchema = z.discriminatedUnion('type', [
  z.object({
    type: z.literal('rooms'),
    tabId: z.string().min(1),
    rooms: z.array(z.string()),
  }),
  z.object({
    type: z.literal('rooms_leave'),
    tabId: z.string().min(1),
  }),
  z.object({
    type: z.literal('leader'),
    tabId: z.string().min(1),
    connected: z.boolean(),
  }),
  z.object({
    type: z.literal('connected'),
    tabId: z.string().min(1),
    connected: z.boolean(),
  }),
  z.object({
    type: z.literal('event'),
    tabId: z.string().min(1),
    event: portalEventSchema,
  }),
])

type ChannelMessage = z.infer<typeof channelMessageSchema>

interface LocalSubscription {
  roomIds: string[]
  onEvent: (event: PortalEvent) => void
  onConnected?: (connected: boolean) => void
}

export function normalizePortalEventRooms(rooms: readonly string[] | undefined): string[] {
  if (!rooms?.length) return []
  const unique = new Set<string>()
  for (const room of rooms) {
    const parsed = uuidSchema.safeParse(room)
    if (!parsed.success) continue
    unique.add(parsed.data.toLowerCase())
  }
  return Array.from(unique).sort().slice(0, MAX_ROOMS)
}

function normalizeBaseUrl(raw: unknown, stripSuffix?: RegExp): string | null {
  const value = raw instanceof URL ? raw.href : raw
  if (typeof value !== 'string') return null
  const trimmed = value.trim()
  if (!trimmed) return null
  try {
    const endpoint = new URL(trimmed)
    if (
      endpoint.username ||
      endpoint.password ||
      endpoint.search ||
      endpoint.hash ||
      (endpoint.protocol !== 'https:' &&
        !(endpoint.protocol === 'http:' && LOCAL_HOSTS.has(endpoint.hostname)))
    ) {
      return null
    }
    let path = endpoint.pathname.replace(/\/+$/, '')
    if (stripSuffix) path = path.replace(stripSuffix, '')
    return endpoint.origin + path
  } catch {
    return null
  }
}

export function resolvePortalEventsBaseUrl(client: SupabaseClient, explicit?: string): string | null {
  if (explicit !== undefined) return normalizeBaseUrl(explicit)
  const record = client as unknown as {
    supabaseUrl?: unknown
    functionsUrl?: unknown
    restUrl?: unknown
  }
  return (
    normalizeBaseUrl(record.supabaseUrl) ??
    normalizeBaseUrl(record.functionsUrl, /\/functions\/v1$/) ??
    normalizeBaseUrl(record.restUrl, /\/rest\/v1$/)
  )
}

function jitterDelay(baseMs: number): number {
  return Math.round(baseMs * (0.75 + Math.random() * 0.5))
}

function sameStringArray(a: readonly string[], b: readonly string[]): boolean {
  if (a.length !== b.length) return false
  for (let i = 0; i < a.length; i += 1) {
    if (a[i] !== b[i]) return false
  }
  return true
}

function isOnline(): boolean {
  return typeof navigator === 'undefined' || navigator.onLine !== false
}

function isVisible(): boolean {
  return typeof document === 'undefined' || !document.hidden
}

function canConnectNow(): boolean {
  return isOnline() && isVisible()
}

/**
 * Incremental SSE frame parser handling arbitrary chunk boundaries, CRLF/LF/CR
 * line endings, comment lines (e.g. `: keepalive`), and Zod payload validation.
 */
export function createSseParser(onEvent: (event: PortalEvent) => void) {
  let buffer = ''
  let sawTrailingCr = false
  let dataLines: string[] = []

  function dispatchFrame() {
    if (!dataLines.length) return
    const raw = dataLines.join('\n')
    dataLines = []
    let parsed: unknown
    try {
      parsed = JSON.parse(raw)
    } catch {
      return
    }
    const validated = portalEventSchema.safeParse(parsed)
    if (!validated.success) return
    onEvent(validated.data)
  }

  function processLine(line: string) {
    if (line === '') {
      dispatchFrame()
      return
    }
    if (line.startsWith(':')) return
    const colon = line.indexOf(':')
    const field = colon === -1 ? line : line.slice(0, colon)
    let value = colon === -1 ? '' : line.slice(colon + 1)
    if (value.startsWith(' ')) value = value.slice(1)
    if (field === 'data') {
      dataLines.push(value)
    }
  }

  function push(chunk: string) {
    if (!chunk) return
    let input = chunk
    if (sawTrailingCr) {
      sawTrailingCr = false
      if (input.startsWith('\n')) input = input.slice(1)
    }
    if (input.endsWith('\r')) {
      sawTrailingCr = true
      buffer += input.slice(0, -1) + '\n'
    } else {
      buffer += input
    }
    let start = 0
    for (let i = 0; i < buffer.length; i += 1) {
      const ch = buffer.charCodeAt(i)
      if (ch === 10 || ch === 13) {
        processLine(buffer.slice(start, i))
        if (ch === 13 && i + 1 < buffer.length && buffer.charCodeAt(i + 1) === 10) {
          i += 1
        }
        start = i + 1
      }
    }
    buffer = buffer.slice(start)
  }

  function flush() {
    if (buffer.length > 0) {
      processLine(buffer)
      buffer = ''
    }
    sawTrailingCr = false
    dispatchFrame()
  }

  return { push, flush }
}

function getLockManager(): LockManager | undefined {
  if (typeof navigator === 'undefined') return undefined
  const locks = navigator.locks
  return locks && typeof locks.request === 'function' ? locks : undefined
}

function hasBroadcastChannel(): boolean {
  return typeof BroadcastChannel === 'function'
}

class ActorEventHub {
  readonly actorId: string
  private readonly tabId = safeRandomUuid()
  private client: SupabaseClient
  private baseUrl: string | null
  private getAccessToken?: () => Promise<string | null>
  private readonly subscriptions = new Map<symbol, LocalSubscription>()
  private readonly remoteRooms = new Map<string, string[]>()
  private channel: BroadcastChannel | null = null
  private lockController: AbortController | null = null
  private releaseLock: (() => void) | null = null
  private streamController: AbortController | null = null
  private reconnectTimer: ReturnType<typeof setTimeout> | undefined
  private roomReconnectTimer: ReturnType<typeof setTimeout> | undefined
  private stableTimer: ReturnType<typeof setTimeout> | undefined
  private isLeader = false
  private isConnected = false
  private hasConnectedOnce = false
  private needsResyncOnNextOpen = false
  private authHalted = false
  private disposed = false
  private reconnectAttempt = 0
  private lastLocalRooms: string[] = []
  private activeStreamRooms: string[] = []
  private connectEpoch = 0

  private started = false

  constructor(options: SubscribePortalEventsOptions) {
    this.actorId = options.actorId
    this.client = options.client
    this.baseUrl = resolvePortalEventsBaseUrl(options.client, options.baseUrl)
    this.getAccessToken = options.getAccessToken
  }

  start() {
    if (this.started || this.disposed) return
    this.started = true
    this.lastLocalRooms = this.localRooms()
    this.startCoordination()
  }

  add(options: SubscribePortalEventsOptions): () => void {
    this.client = options.client
    if (options.baseUrl !== undefined || this.baseUrl === null) {
      this.baseUrl = resolvePortalEventsBaseUrl(options.client, options.baseUrl)
    }
    if (options.getAccessToken) {
      this.getAccessToken = options.getAccessToken
    }
    const token = Symbol('portal-event-sub')
    this.subscriptions.set(token, {
      roomIds: normalizePortalEventRooms(options.roomIds),
      onEvent: options.onEvent,
      onConnected: options.onConnected,
    })
    if (this.isConnected) {
      try {
        options.onConnected?.(true)
      } catch {
        // Subscriber callback errors must not break event hub state.
      }
    }
    if (this.started) {
      this.onLocalRoomsChanged()
    }
    return () => {
      if (!this.subscriptions.delete(token)) return
      if (this.subscriptions.size === 0) {
        if (!this.isLeader) {
          this.postMessage({ type: 'rooms_leave', tabId: this.tabId })
        }
        this.dispose()
        hubs.delete(this.actorId)
        syncGlobalListeners()
        return
      }
      this.onLocalRoomsChanged()
    }
  }

  handleEnvironmentResume() {
    if (this.disposed || this.authHalted || !this.isLeader || !canConnectNow()) return
    if (this.streamController) return
    this.clearReconnectTimer()
    this.reconnectAttempt = 0
    void this.openStream(false)
  }

  handleEnvironmentPause() {
    if (this.disposed || !this.isLeader) return
    this.clearReconnectTimer()
    this.clearRoomReconnectTimer()
    this.abortStream(true)
  }

  handlePageHide() {
    if (!this.isLeader) {
      this.postMessage({ type: 'rooms_leave', tabId: this.tabId })
    }
  }

  dispose() {
    if (this.disposed) return
    this.disposed = true
    this.connectEpoch += 1
    this.clearReconnectTimer()
    this.clearRoomReconnectTimer()
    this.clearStableTimer()
    this.abortStream(false)
    this.setConnected(false, false)
    this.lockController?.abort()
    this.lockController = null
    const release = this.releaseLock
    this.releaseLock = null
    release?.()
    this.closeChannel()
    this.remoteRooms.clear()
    this.subscriptions.clear()
  }

  private localRooms(): string[] {
    const merged: string[] = []
    for (const sub of this.subscriptions.values()) {
      for (const room of sub.roomIds) merged.push(room)
    }
    return normalizePortalEventRooms(merged)
  }

  private aggregatedRooms(): string[] {
    const merged = this.localRooms()
    for (const rooms of this.remoteRooms.values()) {
      for (const room of rooms) merged.push(room)
    }
    return normalizePortalEventRooms(merged)
  }

  private onLocalRoomsChanged() {
    const nextLocal = this.localRooms()
    if (sameStringArray(nextLocal, this.lastLocalRooms)) return
    this.lastLocalRooms = nextLocal
    if (this.isLeader) {
      this.scheduleRoomReconnect()
    } else {
      this.postMessage({ type: 'rooms', tabId: this.tabId, rooms: nextLocal })
    }
  }

  private scheduleRoomReconnect() {
    if (this.disposed || this.authHalted || !this.isLeader || !canConnectNow()) return
    const nextRooms = this.aggregatedRooms()
    if (this.streamController && sameStringArray(nextRooms, this.activeStreamRooms)) return
    if (!this.streamController) {
      if (this.reconnectTimer !== undefined) return
      void this.openStream(false)
      return
    }
    this.clearRoomReconnectTimer()
    this.roomReconnectTimer = setTimeout(() => {
      this.roomReconnectTimer = undefined
      if (this.disposed || this.authHalted || !this.isLeader || !canConnectNow()) return
      const targetRooms = this.aggregatedRooms()
      if (sameStringArray(targetRooms, this.activeStreamRooms)) return
      this.reconnectAttempt = 0
      void this.openStream(true)
    }, ROOM_RECONNECT_DEBOUNCE_MS)
  }

  private startCoordination() {
    const locks = getLockManager()
    if (!locks || !hasBroadcastChannel()) {
      this.isLeader = true
      this.scheduleInitialConnect()
      return
    }
    try {
      const channel = new BroadcastChannel(CHANNEL_PREFIX + this.actorId)
      channel.onmessage = (event: MessageEvent<unknown>) => {
        this.handleChannelMessage(event.data)
      }
      this.channel = channel
    } catch {
      this.isLeader = true
      this.scheduleInitialConnect()
      return
    }
    const controller = new AbortController()
    this.lockController = controller
    const lockName = LEADER_LOCK_PREFIX + this.actorId
    void locks
      .request(lockName, { mode: 'exclusive', signal: controller.signal }, async () => {
        if (this.disposed || controller.signal.aborted) return
        this.isLeader = true
        this.postMessage({ type: 'leader', tabId: this.tabId, connected: this.isConnected })
        this.scheduleInitialConnect()
        await new Promise<void>((resolve) => {
          this.releaseLock = resolve
        })
      })
      .catch((error: unknown) => {
        if (this.disposed || controller.signal.aborted) return
        const name = error instanceof Error ? error.name : ''
        if (name === 'SecurityError' || name === 'NotSupportedError') {
          this.closeChannel()
          this.isLeader = true
          this.scheduleInitialConnect()
        }
      })
  }

  private scheduleInitialConnect() {
    if (this.disposed || this.authHalted || !this.isLeader) return
    if (!canConnectNow()) return
    void this.openStream(false)
  }

  private handleChannelMessage(raw: unknown) {
    if (this.disposed) return
    const parsed = channelMessageSchema.safeParse(raw)
    if (!parsed.success) return
    const msg: ChannelMessage = parsed.data
    if (msg.tabId === this.tabId) return
    switch (msg.type) {
      case 'rooms': {
        if (!this.isLeader) return
        const normalized = normalizePortalEventRooms(msg.rooms)
        if (normalized.length > 0) this.remoteRooms.set(msg.tabId, normalized)
        else this.remoteRooms.delete(msg.tabId)
        this.postMessage({ type: 'connected', tabId: this.tabId, connected: this.isConnected })
        this.scheduleRoomReconnect()
        break
      }
      case 'rooms_leave': {
        if (!this.isLeader) return
        if (this.remoteRooms.delete(msg.tabId)) {
          this.scheduleRoomReconnect()
        }
        break
      }
      case 'leader': {
        if (this.isLeader) return
        this.setConnected(msg.connected, false)
        this.postMessage({ type: 'rooms', tabId: this.tabId, rooms: this.localRooms() })
        break
      }
      case 'connected': {
        if (this.isLeader) return
        this.setConnected(msg.connected, false)
        break
      }
      case 'event': {
        if (this.isLeader) return
        this.dispatchEvent(msg.event, false)
        break
      }
    }
  }

  private postMessage(msg: ChannelMessage) {
    try {
      this.channel?.postMessage(msg)
    } catch {
      // Ignore closed or restricted BroadcastChannel errors.
    }
  }

  private closeChannel() {
    if (!this.channel) return
    try {
      this.channel.close()
    } catch {
      // Ignore close errors.
    }
    this.channel = null
  }

  private setConnected(connected: boolean, broadcast: boolean) {
    const changed = this.isConnected !== connected
    this.isConnected = connected
    if (broadcast && this.isLeader && changed) {
      this.postMessage({ type: 'connected', tabId: this.tabId, connected })
    }
    if (!changed) return
    for (const sub of this.subscriptions.values()) {
      try {
        sub.onConnected?.(connected)
      } catch {
        // Subscriber callback errors must not break event delivery.
      }
    }
  }

  private dispatchEvent(event: PortalEvent, broadcast: boolean) {
    if (broadcast && this.isLeader) {
      this.postMessage({ type: 'event', tabId: this.tabId, event })
    }
    for (const sub of this.subscriptions.values()) {
      try {
        sub.onEvent(event)
      } catch {
        // Subscriber callback errors must not break event delivery.
      }
    }
  }

  private clearReconnectTimer() {
    if (this.reconnectTimer !== undefined) {
      clearTimeout(this.reconnectTimer)
      this.reconnectTimer = undefined
    }
  }

  private clearRoomReconnectTimer() {
    if (this.roomReconnectTimer !== undefined) {
      clearTimeout(this.roomReconnectTimer)
      this.roomReconnectTimer = undefined
    }
  }

  private clearStableTimer() {
    if (this.stableTimer !== undefined) {
      clearTimeout(this.stableTimer)
      this.stableTimer = undefined
    }
  }

  private abortStream(markDisconnected: boolean) {
    this.clearStableTimer()
    const controller = this.streamController
    this.streamController = null
    if (controller) {
      controller.abort()
    }
    if (markDisconnected) {
      this.needsResyncOnNextOpen = this.hasConnectedOnce
      this.setConnected(false, true)
    }
  }

  private scheduleReconnect() {
    if (this.disposed || this.authHalted || !this.isLeader || !canConnectNow()) return
    this.clearReconnectTimer()
    const idx = Math.min(this.reconnectAttempt, RECONNECT_DELAYS_MS.length - 1)
    const base = RECONNECT_DELAYS_MS[idx] ?? 30_000
    this.reconnectAttempt += 1
    this.reconnectTimer = setTimeout(() => {
      this.reconnectTimer = undefined
      if (this.disposed || this.authHalted || !this.isLeader || !canConnectNow()) return
      void this.openStream(false)
    }, jitterDelay(base))
  }

  private async resolveToken(): Promise<string | null> {
    if (this.getAccessToken) {
      try {
        const token = await this.getAccessToken()
        return typeof token === 'string' && token.length > 0 ? token : null
      } catch {
        return null
      }
    }
    const active = getActivePortalSession()
    if (active !== null) {
      if (active.user.id !== this.actorId || !active.access_token) return null
      return active.access_token
    }
    try {
      const { data, error } = await this.client.auth.getSession()
      if (error || !data.session || data.session.user.id !== this.actorId || !data.session.access_token) {
        return null
      }
      return data.session.access_token
    } catch {
      return null
    }
  }

  private async openStream(isRoomUpdate: boolean) {
    if (this.disposed || this.authHalted || !this.isLeader || !canConnectNow()) return
    this.clearReconnectTimer()
    this.clearRoomReconnectTimer()
    const epoch = ++this.connectEpoch
    this.abortStream(false)
    if (!this.baseUrl) {
      this.baseUrl = resolvePortalEventsBaseUrl(this.client)
    }
    if (!this.baseUrl) {
      this.setConnected(false, true)
      return
    }
    const rooms = this.aggregatedRooms()
    this.activeStreamRooms = rooms
    const controller = new AbortController()
    this.streamController = controller
    const token = await this.resolveToken()
    if (this.disposed || epoch !== this.connectEpoch || controller.signal.aborted) return
    if (!token) {
      if (this.streamController === controller) this.streamController = null
      this.authHalted = true
      this.setConnected(false, true)
      return
    }
    const query = rooms.length > 0 ? `?rooms=${rooms.join(',')}` : ''
    const url = `${this.baseUrl}/functions/v1/portal-api/events${query}`
    let reader: ReadableStreamDefaultReader<Uint8Array> | undefined
    let shouldRetry = false
    try {
      const response = await fetch(url, {
        method: 'GET',
        headers: {
          Authorization: `Bearer ${token}`,
          Accept: 'text/event-stream',
        },
        cache: 'no-store',
        signal: controller.signal,
      })
      if (this.disposed || epoch !== this.connectEpoch || controller.signal.aborted) return
      if (response.status === 401 || response.status === 403) {
        this.authHalted = true
        this.setConnected(false, true)
        return
      }
      const contentType = response.headers.get('content-type') ?? ''
      if (
        !response.ok ||
        !response.body ||
        (contentType && !contentType.toLowerCase().includes('text/event-stream'))
      ) {
        this.needsResyncOnNextOpen = this.hasConnectedOnce
        this.setConnected(false, true)
        shouldRetry = true
        return
      }
      const emitResync = !isRoomUpdate && this.needsResyncOnNextOpen
      this.hasConnectedOnce = true
      this.needsResyncOnNextOpen = false
      this.setConnected(true, true)
      this.clearStableTimer()
      this.stableTimer = setTimeout(() => {
        this.stableTimer = undefined
        if (this.streamController === controller && !controller.signal.aborted) {
          this.reconnectAttempt = 0
        }
      }, STABLE_CONNECTION_RESET_MS)
      if (emitResync) {
        this.dispatchEvent({ kind: 'resync' }, true)
      }
      const decoder = new TextDecoder('utf-8')
      const parser = createSseParser((event) => {
        if (this.disposed || epoch !== this.connectEpoch || controller.signal.aborted) return
        this.dispatchEvent(event, true)
      })
      reader = response.body.getReader()
      for (;;) {
        const { done, value } = await reader.read()
        if (this.disposed || epoch !== this.connectEpoch || controller.signal.aborted) break
        if (done) {
          parser.push(decoder.decode())
          parser.flush()
          this.needsResyncOnNextOpen = true
          this.setConnected(false, true)
          shouldRetry = true
          break
        }
        if (value) {
          parser.push(decoder.decode(value, { stream: true }))
        }
      }
    } catch {
      if (this.disposed || epoch !== this.connectEpoch || controller.signal.aborted) return
      this.needsResyncOnNextOpen = this.hasConnectedOnce
      this.setConnected(false, true)
      shouldRetry = true
    } finally {
      this.clearStableTimer()
      if (reader) {
        void reader.cancel().catch(() => {})
      }
      if (this.streamController === controller) {
        this.streamController = null
      }
      if (shouldRetry && !this.disposed && epoch === this.connectEpoch && !this.authHalted) {
        this.scheduleReconnect()
      }
    }
  }
}

const hubs = new Map<string, ActorEventHub>()
let listenersAttached = false

function handleVisibilityChange() {
  if (isVisible()) {
    for (const hub of hubs.values()) hub.handleEnvironmentResume()
  } else {
    for (const hub of hubs.values()) hub.handleEnvironmentPause()
  }
}

function handleOnline() {
  for (const hub of hubs.values()) hub.handleEnvironmentResume()
}

function handleOffline() {
  for (const hub of hubs.values()) hub.handleEnvironmentPause()
}

function handlePageHide() {
  for (const hub of hubs.values()) hub.handlePageHide()
}

function syncGlobalListeners() {
  const shouldAttach = hubs.size > 0
  if (
    shouldAttach &&
    !listenersAttached &&
    typeof window !== 'undefined' &&
    typeof document !== 'undefined'
  ) {
    listenersAttached = true
    document.addEventListener('visibilitychange', handleVisibilityChange)
    window.addEventListener('online', handleOnline)
    window.addEventListener('offline', handleOffline)
    window.addEventListener('pagehide', handlePageHide)
  } else if (
    !shouldAttach &&
    listenersAttached &&
    typeof window !== 'undefined' &&
    typeof document !== 'undefined'
  ) {
    listenersAttached = false
    document.removeEventListener('visibilitychange', handleVisibilityChange)
    window.removeEventListener('online', handleOnline)
    window.removeEventListener('offline', handleOffline)
    window.removeEventListener('pagehide', handlePageHide)
  }
}

/** Close all active SSE streams, release leader locks, and clear subscriber state. */
export function stopPortalEvents(): void {
  const active = Array.from(hubs.values())
  hubs.clear()
  for (const hub of active) {
    hub.dispose()
  }
  syncGlobalListeners()
}

/**
 * Subscribe to the actor's multiplexed Axum SSE invalidation stream.
 * Uses cross-tab leader election when `navigator.locks` and `BroadcastChannel` are available.
 */
export function subscribePortalEvents(options: SubscribePortalEventsOptions): () => void {
  if (!options.actorId) return () => {}
  let hub = hubs.get(options.actorId)
  const isNew = !hub
  if (!hub) {
    hub = new ActorEventHub(options)
    hubs.set(options.actorId, hub)
    syncGlobalListeners()
  }
  const unsubscribe = hub.add(options)
  if (isNew) {
    hub.start()
  }
  return unsubscribe
}

registerPortalCacheClearHook(stopPortalEvents)
