import { useState, useToast } from '#imports'
import { computed, onScopeDispose, readonly, ref, shallowRef, watch } from 'vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { abortSignalTimeout } from '~/lib/abort-signal'
import { appendNotifications, type NotificationItem } from '~/lib/notifications'
import { subscribePortalEvents } from '~/lib/portal-events'
import { registerPortalCacheClearHook } from '~/lib/query-client'
import { scopedReadRpc, scopedRpc } from '~/lib/scoped-rpc'

export interface NotificationMutationEvent {
  seq: number
  actorId: string
  kind: 'item' | 'all'
  id?: string
  readAt?: string | null
  cutoff?: string
}

const POPOVER_LIMIT = 8
const POLL_INTERVAL_MS = 60_000
const SSE_POLL_INTERVAL_MS = 300_000
const EVENT_DEBOUNCE_MS = 150
const STALE_AFTER_MS = 15_000

const items = shallowRef<readonly NotificationItem[]>([])
const asOf = ref('')
const quietActive = ref(false)
const attentionCount = ref(0)
const unreadOnly = ref(false)
const loading = ref(false)
const busy = ref(false)
const lastFetchedAt = ref(0)
const lastMutation = shallowRef<NotificationMutationEvent | null>(null)

let mutationSeq = 0
let activeActorId = ''
let subscribers = 0
let pollTimer: ReturnType<typeof setTimeout> | undefined
let eventDebounceTimer: ReturnType<typeof setTimeout> | undefined
let activeController: AbortController | undefined
let listenersAttached = false
let sseConnected = false
let sseActorId = ''
let unsubscribeEvents: (() => void) | undefined
let activeRefresh: ((options?: { force?: boolean; unreadOnly?: boolean }) => Promise<void>) | undefined
const clearUnreadCountHooks = new Set<() => void>()

registerPortalCacheClearHook(() => {
  resetState()
  for (const cb of clearUnreadCountHooks) cb()
})

function handleGlobalVisibility() {
  if (document.hidden) clearTimer()
  else void activeRefresh?.()
}

function handleGlobalOffline() {
  clearTimer()
}

function handleGlobalOnline() {
  void activeRefresh?.({ force: true })
}

function clearTimer() {
  if (pollTimer !== undefined) {
    clearTimeout(pollTimer)
    pollTimer = undefined
  }
}

function clearEventDebounce() {
  if (eventDebounceTimer !== undefined) {
    clearTimeout(eventDebounceTimer)
    eventDebounceTimer = undefined
  }
}

function stopEventsSubscription() {
  clearEventDebounce()
  const unsub = unsubscribeEvents
  unsubscribeEvents = undefined
  sseActorId = ''
  sseConnected = false
  unsub?.()
}

function abortActiveFetch() {
  if (activeController) {
    activeController.abort()
    activeController = undefined
  }
  loading.value = false
}

function resetState() {
  stopEventsSubscription()
  abortActiveFetch()
  clearTimer()
  items.value = []
  asOf.value = ''
  quietActive.value = false
  attentionCount.value = 0
  unreadOnly.value = false
  loading.value = false
  busy.value = false
  lastFetchedAt.value = 0
  lastMutation.value = null
  activeActorId = ''
}

export function useUnreadNotifications() {
  const unreadCount = useState<number>('luminovia-unread-notifications', () => 0)
  const toast = useToast()
  const client = usePortal()
  const { session, authenticated } = usePortalAuth()

  function scheduleNext() {
    clearTimer()
    if (
      subscribers <= 0 ||
      !authenticated.value ||
      !activeActorId ||
      typeof document === 'undefined' ||
      document.hidden ||
      (typeof navigator !== 'undefined' && !navigator.onLine)
    ) {
      return
    }
    const intervalMs = sseConnected ? SSE_POLL_INTERVAL_MS : POLL_INTERVAL_MS
    pollTimer = setTimeout(() => {
      void refresh({ force: true })
    }, intervalMs)
  }

  function syncEventsSubscription() {
    if (!client || subscribers <= 0 || !authenticated.value || !activeActorId) {
      stopEventsSubscription()
      return
    }
    if (unsubscribeEvents && sseActorId === activeActorId) return
    stopEventsSubscription()
    const targetActor = activeActorId
    const targetActorLower = targetActor.toLowerCase()
    sseActorId = targetActor
    unsubscribeEvents = subscribePortalEvents({
      client,
      actorId: targetActor,
      onEvent: (event) => {
        if (subscribers <= 0 || !authenticated.value || activeActorId !== targetActor) return
        if (event.kind !== 'notification' && event.kind !== 'resync') return
        if (
          event.kind === 'notification' &&
          event.user_id &&
          event.user_id.toLowerCase() !== targetActorLower
        ) {
          return
        }
        clearEventDebounce()
        eventDebounceTimer = setTimeout(() => {
          eventDebounceTimer = undefined
          if (subscribers <= 0 || !authenticated.value || activeActorId !== targetActor) return
          void refresh({ force: true })
        }, EVENT_DEBOUNCE_MS)
      },
      onConnected: (ready) => {
        if (sseActorId !== targetActor) return
        const changed = sseConnected !== ready
        sseConnected = ready
        if (changed) scheduleNext()
      },
    })
  }

  async function refresh(options?: { force?: boolean; unreadOnly?: boolean }) {
    const actor = session.value
    if (!client || !authenticated.value || !actor) {
      resetState()
      unreadCount.value = 0
      return
    }
    const actorChanged = activeActorId !== actor.user.id
    const nextUnreadOnly = actorChanged
      ? (options?.unreadOnly ?? false)
      : (options?.unreadOnly ?? unreadOnly.value)
    const filterChanged = nextUnreadOnly !== unreadOnly.value
    if (actorChanged) {
      resetState()
      unreadCount.value = 0
      activeActorId = actor.user.id
    }
    syncEventsSubscription()
    unreadOnly.value = nextUnreadOnly
    if (typeof navigator !== 'undefined' && !navigator.onLine) {
      clearTimer()
      return
    }
    const isFresh =
      !options?.force &&
      !actorChanged &&
      !filterChanged &&
      lastFetchedAt.value > 0 &&
      Date.now() - lastFetchedAt.value < STALE_AFTER_MS
    if (isFresh) {
      scheduleNext()
      return
    }
    abortActiveFetch()
    const controller = new AbortController()
    activeController = controller
    loading.value = true
    try {
      const data = await scopedReadRpc(
        { client, session: actor, signal: controller.signal, permissions: [] },
        'notification_inbox',
        {
          p_limit: POPOVER_LIMIT,
          p_unread_only: nextUnreadOnly,
          p_before_at: null,
          p_before_id: null,
        },
      )
      controller.signal.throwIfAborted()
      const parsed = appendNotifications(data, nextUnreadOnly)
      if (session.value?.user.id !== actor.user.id || activeActorId !== actor.user.id) return
      items.value = parsed.items
      asOf.value = parsed.as_of
      unreadCount.value = parsed.unread_count
      quietActive.value = Boolean(parsed.quiet_active)
      attentionCount.value = parsed.quiet_active ? (parsed.attention_count ?? 0) : 0
      lastFetchedAt.value = Date.now()
    } catch {
      /* Silent best-effort polling: ignore offline, auth, abort, or mock gaps. */
    } finally {
      if (activeController === controller) {
        activeController = undefined
        loading.value = false
        scheduleNext()
      } else if (
        !activeController &&
        controller.signal.aborted &&
        activeActorId === actor.user.id &&
        session.value?.user.id === actor.user.id
      ) {
        scheduleNext()
      }
    }
  }

  async function toggleUnreadFilter() {
    await refresh({ force: true, unreadOnly: !unreadOnly.value })
  }

  async function markRead(id: string, read = true) {
    const actor = session.value
    if (!client || !authenticated.value || !actor || busy.value) return
    const actorId = actor.user.id
    const previousItems = items.value
    const previousCount = unreadCount.value
    const target = previousItems.find((row) => row.id === id)
    if (!target) return
    const wasUnread = target.read_at === null
    if (wasUnread === !read) return
    abortActiveFetch()
    const nextReadAt = read ? asOf.value || new Date().toISOString() : null
    items.value =
      read && unreadOnly.value
        ? previousItems.filter((row) => row.id !== id)
        : previousItems.map((row) => (row.id === id ? { ...row, read_at: nextReadAt } : row))
    unreadCount.value = Math.max(0, previousCount + (read ? -1 : 1))
    lastMutation.value = { seq: ++mutationSeq, actorId, kind: 'item', id, readAt: nextReadAt }
    busy.value = true
    try {
      await scopedRpc(
        { client, session: actor, signal: abortSignalTimeout(15_000), permissions: [] },
        'mark_notifications',
        { p_ids: [id], p_all_before: null, p_read: read },
      )
      if (session.value?.user.id === actorId && activeActorId === actorId) {
        lastFetchedAt.value = Date.now()
      }
    } catch {
      if (session.value?.user.id === actorId && activeActorId === actorId) {
        items.value = previousItems
        unreadCount.value = previousCount
        lastMutation.value = { seq: ++mutationSeq, actorId, kind: 'item', id, readAt: target.read_at }
        toast.add({
          title: 'Benachrichtigung konnte nicht aktualisiert werden.',
          description: 'Bitte versuche es erneut.',
          color: 'error',
        })
      }
    } finally {
      if (session.value?.user.id === actorId || activeActorId === '') busy.value = false
      if (session.value?.user.id === actorId && activeActorId === actorId) scheduleNext()
    }
  }

  async function markAllRead() {
    const actor = session.value
    if (!client || !authenticated.value || !actor || busy.value || unreadCount.value === 0) return
    const actorId = actor.user.id
    if (!asOf.value) {
      await refresh({ force: true })
      if (session.value?.user.id !== actorId || !asOf.value) return
    }
    abortActiveFetch()
    const cutoff = asOf.value
    const previousItems = items.value
    const previousCount = unreadCount.value
    const previousAttention = attentionCount.value
    items.value = unreadOnly.value
      ? []
      : previousItems.map((row) => (row.read_at ? row : { ...row, read_at: cutoff }))
    unreadCount.value = 0
    attentionCount.value = 0
    lastMutation.value = { seq: ++mutationSeq, actorId, kind: 'all', cutoff }
    busy.value = true
    try {
      await scopedRpc(
        { client, session: actor, signal: abortSignalTimeout(15_000), permissions: [] },
        'mark_notifications',
        { p_ids: null, p_all_before: cutoff, p_read: true },
      )
      if (session.value?.user.id === actorId && activeActorId === actorId) {
        lastFetchedAt.value = Date.now()
      }
    } catch {
      if (session.value?.user.id === actorId && activeActorId === actorId) {
        items.value = previousItems
        unreadCount.value = previousCount
        attentionCount.value = previousAttention
        toast.add({
          title: 'Benachrichtigungen konnten nicht als gelesen markiert werden.',
          description: 'Bitte versuche es erneut.',
          color: 'error',
        })
        void refresh({ force: true })
      }
    } finally {
      if (session.value?.user.id === actorId || activeActorId === '') busy.value = false
      if (session.value?.user.id === actorId && activeActorId === actorId) scheduleNext()
    }
  }

  function syncUnreadCount(count: number) {
    unreadCount.value = Math.max(0, count)
    if (count === 0) attentionCount.value = 0
  }

  function syncItemReadState(id: string, readAt: string | null) {
    if (!items.value.some((row) => row.id === id)) return
    items.value =
      readAt !== null && unreadOnly.value
        ? items.value.filter((row) => row.id !== id)
        : items.value.map((row) => (row.id === id ? { ...row, read_at: readAt } : row))
  }

  function syncAllReadState(cutoff: string) {
    items.value = unreadOnly.value
      ? []
      : items.value.map((row) => (row.read_at ? row : { ...row, read_at: cutoff }))
    unreadCount.value = 0
    attentionCount.value = 0
  }

  function syncAsOf(serverAsOf: string) {
    if (serverAsOf) asOf.value = serverAsOf
  }

  function reset() {
    resetState()
    unreadCount.value = 0
  }

  const clearCountHook = () => {
    unreadCount.value = 0
  }
  clearUnreadCountHooks.add(clearCountHook)
  onScopeDispose(() => {
    clearUnreadCountHooks.delete(clearCountHook)
  })

  function startPolling() {
    activeRefresh = refresh
    subscribers++
    if (!listenersAttached && typeof window !== 'undefined' && typeof document !== 'undefined') {
      listenersAttached = true
      document.addEventListener('visibilitychange', handleGlobalVisibility)
      window.addEventListener('online', handleGlobalOnline)
      window.addEventListener('offline', handleGlobalOffline)
    }
    watch(
      [authenticated, () => session.value?.user.id ?? ''],
      ([ok, userId]) => {
        if (!ok || !userId) {
          reset()
          return
        }
        void refresh()
      },
      { immediate: true },
    )
    onScopeDispose(() => {
      subscribers = Math.max(0, subscribers - 1)
      if (subscribers === 0) {
        activeRefresh = undefined
        stopEventsSubscription()
        clearTimer()
        abortActiveFetch()
        if (listenersAttached && typeof window !== 'undefined' && typeof document !== 'undefined') {
          listenersAttached = false
          document.removeEventListener('visibilitychange', handleGlobalVisibility)
          window.removeEventListener('online', handleGlobalOnline)
          window.removeEventListener('offline', handleGlobalOffline)
        }
      }
    })
  }

  return {
    unreadCount: computed(() => unreadCount.value),
    items: readonly(items),
    quietActive: readonly(quietActive),
    attentionCount: readonly(attentionCount),
    unreadOnly: readonly(unreadOnly),
    loading: readonly(loading),
    busy: readonly(busy),
    lastMutation: readonly(lastMutation),
    refresh,
    toggleUnreadFilter,
    markRead,
    markAllRead,
    syncUnreadCount,
    syncItemReadState,
    syncAllReadState,
    syncAsOf,
    startPolling,
    reset,
  }
}
