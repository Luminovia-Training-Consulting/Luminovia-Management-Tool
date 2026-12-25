import type { SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { subscribePortalEvents } from './portal-events'

const DEBOUNCE_MS = 150
const FALLBACK_POLL_MS = 30_000

// Realtime is an invalidation hint. Only an authenticated RPC may populate the thread.
export function watchChat(
  client: SupabaseClient,
  actor: string,
  room: string,
  events: {
    refresh: () => Promise<void>
    revoke: () => void
    connected: (ready: boolean) => void
  },
) {
  z.uuid().parse(actor)
  z.uuid().parse(room)
  const normalizedActor = actor.toLowerCase()
  const normalizedRoom = room.toLowerCase()
  let active = true
  let running = false
  let queued = false
  let isConnected = false
  let hasConnected = false
  let timer: ReturnType<typeof setTimeout> | undefined
  let pollTimer: ReturnType<typeof setTimeout> | undefined

  function canPoll() {
    return (
      active &&
      !isConnected &&
      (typeof document === 'undefined' || !document.hidden) &&
      (typeof navigator === 'undefined' || navigator.onLine !== false)
    )
  }

  function clearPoll() {
    if (pollTimer !== undefined) {
      clearTimeout(pollTimer)
      pollTimer = undefined
    }
  }

  function runRefresh() {
    if (!active) return
    if (running) {
      queued = true
      return
    }
    running = true
    queued = false
    void Promise.resolve()
      .then(() => events.refresh())
      .catch(() => {
        // Keep invalidation loop alive on transient refresh errors.
      })
      .finally(() => {
        running = false
        if (queued) schedule()
      })
  }

  function schedule() {
    if (!active) return
    queued = true
    if (running || timer !== undefined) return
    timer = setTimeout(() => {
      timer = undefined
      runRefresh()
    }, DEBOUNCE_MS)
  }

  function schedulePoll() {
    clearPoll()
    if (!canPoll()) return
    pollTimer = setTimeout(() => {
      pollTimer = undefined
      if (!canPoll()) return
      runRefresh()
      schedulePoll()
    }, FALLBACK_POLL_MS)
  }

  function handleEnvironmentChange() {
    if (canPoll()) {
      if (pollTimer === undefined) schedulePoll()
    } else {
      clearPoll()
    }
  }

  let listenersAttached = false
  function detachListeners() {
    if (!listenersAttached) return
    listenersAttached = false
    if (typeof document !== 'undefined') {
      document.removeEventListener('visibilitychange', handleEnvironmentChange)
    }
    if (typeof window !== 'undefined') {
      window.removeEventListener('online', handleEnvironmentChange)
      window.removeEventListener('offline', handleEnvironmentChange)
    }
  }

  let unsubscribe = () => {}

  function stop() {
    if (!active) return
    active = false
    clearTimeout(timer)
    timer = undefined
    clearPoll()
    detachListeners()
    unsubscribe()
  }

  if (typeof document !== 'undefined') {
    listenersAttached = true
    document.addEventListener('visibilitychange', handleEnvironmentChange)
  }
  if (typeof window !== 'undefined') {
    listenersAttached = true
    window.addEventListener('online', handleEnvironmentChange)
    window.addEventListener('offline', handleEnvironmentChange)
  }

  unsubscribe = subscribePortalEvents({
    client,
    actorId: actor,
    roomIds: [normalizedRoom],
    onEvent: (event) => {
      if (!active) return
      const eventRoom = event.room_id?.toLowerCase() ?? null
      const eventUser = event.user_id?.toLowerCase() ?? null
      if (event.kind === 'chat_revoked') {
        if (eventRoom === normalizedRoom && (eventUser === null || eventUser === normalizedActor)) {
          stop()
          events.revoke()
        }
        return
      }
      if (event.kind === 'resync') {
        schedule()
        return
      }
      if (
        (event.kind === 'chat_message' || event.kind === 'chat_member') &&
        (eventRoom === null || eventRoom === normalizedRoom)
      ) {
        schedule()
      }
    },
    onConnected: (ready) => {
      if (!active) return
      isConnected = ready
      events.connected(ready)
      if (ready) {
        clearPoll()
        if (hasConnected) schedule()
        else hasConnected = true
      } else {
        schedulePoll()
      }
    },
  })

  if (active && !isConnected) {
    schedulePoll()
  }

  return stop
}
