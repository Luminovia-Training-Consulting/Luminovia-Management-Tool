import { useState } from '#app'
import { computed, onScopeDispose, readonly, ref, shallowRef, watch } from 'vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { appendNotifications, type NotificationItem } from '~/lib/notifications'
import { assertCurrent } from '~/lib/portal-setup'

const POPOVER_LIMIT = 8
const POLL_INTERVAL_MS = 60_000
const STALE_AFTER_MS = 15_000

const items = shallowRef<readonly NotificationItem[]>([])
const asOf = ref('')
const quietActive = ref(false)
const attentionCount = ref(0)
const unreadOnly = ref(false)
const loading = ref(false)
const busy = ref(false)
const lastFetchedAt = ref(0)

let activeActorId = ''
let subscribers = 0
let pollTimer: ReturnType<typeof setTimeout> | undefined
let activeController: AbortController | undefined
let listenersAttached = false
let activeRefresh: ((options?: { force?: boolean; unreadOnly?: boolean }) => Promise<void>) | undefined

function handleGlobalVisibility() {
  if (document.hidden) clearTimer()
  else void activeRefresh?.()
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

function resetState() {
  activeController?.abort()
  activeController = undefined
  clearTimer()
  items.value = []
  asOf.value = ''
  quietActive.value = false
  attentionCount.value = 0
  loading.value = false
  busy.value = false
  lastFetchedAt.value = 0
  activeActorId = ''
}

export function useUnreadNotifications() {
  const unreadCount = useState<number>('luminovia-unread-notifications', () => 0)
  const client = usePortal()
  const { session, authenticated } = usePortalAuth()

  function scheduleNext() {
    clearTimer()
    if (
      subscribers <= 0 ||
      !authenticated.value ||
      typeof document === 'undefined' ||
      document.hidden ||
      (typeof navigator !== 'undefined' && !navigator.onLine)
    ) {
      return
    }
    pollTimer = setTimeout(() => {
      void refresh({ force: true })
    }, POLL_INTERVAL_MS)
  }

  async function refresh(options?: { force?: boolean; unreadOnly?: boolean }) {
    const actor = session.value
    if (!client || !authenticated.value || !actor) {
      resetState()
      unreadCount.value = 0
      return
    }
    if (typeof navigator !== 'undefined' && !navigator.onLine) return
    const nextUnreadOnly = options?.unreadOnly ?? unreadOnly.value
    const actorChanged = activeActorId !== actor.user.id
    const filterChanged = nextUnreadOnly !== unreadOnly.value
    if (actorChanged) {
      resetState()
      unreadCount.value = 0
      activeActorId = actor.user.id
    }
    unreadOnly.value = nextUnreadOnly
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
    activeController?.abort()
    const controller = new AbortController()
    activeController = controller
    loading.value = true
    try {
      await assertCurrent(client, actor)
      controller.signal.throwIfAborted()
      const { data, error } = await client
        .rpc('notification_inbox', {
          p_limit: POPOVER_LIMIT,
          p_unread_only: nextUnreadOnly,
          p_before_at: null,
          p_before_id: null,
        })
        .setHeader('Authorization', 'Bearer ' + actor.access_token)
        .abortSignal(controller.signal)
      controller.signal.throwIfAborted()
      if (error) return
      await assertCurrent(client, actor)
      controller.signal.throwIfAborted()
      const parsed = appendNotifications(data, nextUnreadOnly)
      if (session.value?.user.id !== actor.user.id) return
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
      }
    }
  }

  async function toggleUnreadFilter() {
    await refresh({ force: true, unreadOnly: !unreadOnly.value })
  }

  async function markRead(id: string, read = true) {
    const actor = session.value
    if (!client || !authenticated.value || !actor || busy.value) return
    const previousItems = items.value
    const previousCount = unreadCount.value
    const target = previousItems.find((row) => row.id === id)
    if (!target) return
    const wasUnread = target.read_at === null
    if (wasUnread === !read) return
    activeController?.abort()
    activeController = undefined
    const nextReadAt = read ? new Date().toISOString() : null
    items.value =
      read && unreadOnly.value
        ? previousItems.filter((row) => row.id !== id)
        : previousItems.map((row) => (row.id === id ? { ...row, read_at: nextReadAt } : row))
    unreadCount.value = Math.max(0, previousCount + (read ? -1 : 1))
    busy.value = true
    try {
      await assertCurrent(client, actor)
      const { error } = await client
        .rpc('mark_notifications', { p_ids: [id], p_all_before: null, p_read: read })
        .setHeader('Authorization', 'Bearer ' + actor.access_token)
        .abortSignal(AbortSignal.timeout(15_000))
      if (error) throw error
      lastFetchedAt.value = Date.now()
    } catch {
      items.value = previousItems
      unreadCount.value = previousCount
    } finally {
      busy.value = false
    }
  }

  async function markAllRead() {
    const actor = session.value
    if (!client || !authenticated.value || !actor || busy.value || unreadCount.value === 0) return
    activeController?.abort()
    activeController = undefined
    const cutoff = asOf.value || new Date().toISOString()
    const previousItems = items.value
    const previousCount = unreadCount.value
    const previousAttention = attentionCount.value
    items.value = unreadOnly.value
      ? []
      : previousItems.map((row) => (row.read_at ? row : { ...row, read_at: cutoff }))
    unreadCount.value = 0
    attentionCount.value = 0
    busy.value = true
    try {
      await assertCurrent(client, actor)
      const { error } = await client
        .rpc('mark_notifications', { p_ids: null, p_all_before: cutoff, p_read: true })
        .setHeader('Authorization', 'Bearer ' + actor.access_token)
        .abortSignal(AbortSignal.timeout(15_000))
      if (error) throw error
      lastFetchedAt.value = Date.now()
    } catch {
      items.value = previousItems
      unreadCount.value = previousCount
      attentionCount.value = previousAttention
    } finally {
      busy.value = false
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

  function reset() {
    resetState()
    unreadCount.value = 0
  }

  function startPolling() {
    activeRefresh = refresh
    subscribers++
    if (!listenersAttached && typeof window !== 'undefined' && typeof document !== 'undefined') {
      listenersAttached = true
      document.addEventListener('visibilitychange', handleGlobalVisibility)
      window.addEventListener('online', handleGlobalOnline)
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
        clearTimer()
        activeController?.abort()
        activeController = undefined
        if (listenersAttached && typeof window !== 'undefined' && typeof document !== 'undefined') {
          listenersAttached = false
          document.removeEventListener('visibilitychange', handleGlobalVisibility)
          window.removeEventListener('online', handleGlobalOnline)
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
    refresh,
    toggleUnreadFilter,
    markRead,
    markAllRead,
    syncUnreadCount,
    syncItemReadState,
    syncAllReadState,
    startPolling,
    reset,
  }
}
