import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { ref, shallowRef } from 'vue'
import { abortSignalTimeout } from '~/lib/abort-signal'
import { notificationAction, type NotificationAction } from '~/lib/notification-actions'
import { notificationZone, readNotifications, type Inbox } from '~/lib/notifications'
import { createScopedSessionRpc, sessionRequest } from '~/lib/order-request'
import { readProfile } from '~/lib/profile'
import { fetchPortalQuery } from '~/lib/query-client'
import { accessDenied } from '~/lib/scoped-rpc'

type UnreadMutationEvent = {
  actorId: string
  kind: 'all' | 'item'
  cutoff?: string | null
  id?: string | null
  readAt?: string | null
}

type UnreadStoreAdapter = {
  syncUnreadCount: (count: number) => void
  syncItemReadState: (id: string, readAt: string | null) => void
  syncAllReadState: (cutoff: string) => void
  syncAsOf: (asOf: string) => void
  refresh: (options?: { force?: boolean }) => unknown
}

type ToastAdapter = {
  add: (payload: { title: string; description?: string; color: 'success' | 'error' }) => unknown
}

type UseNotificationsInboxOptions = {
  getClient: () => SupabaseClient | null
  getSession: () => Session | null | undefined
  getIsInternal: () => boolean
  unreadStore: UnreadStoreAdapter
  clearSelection: () => void
  toast: ToastAdapter
}

export function useNotificationsInbox(options: UseNotificationsInboxOptions) {
  const inbox = shallowRef<Inbox>()
  const zone = ref(notificationZone())
  const unreadOnly = ref(false)
  const loading = ref(false)
  const busy = ref(false)
  const failure = ref<'denied' | 'unavailable'>()
  const confirm = ref(false)
  const actionError = ref('')

  let request: AbortController | undefined
  const actionControllers = new Set<AbortController>()

  function startActionController(): AbortController {
    const controller = new AbortController()
    actionControllers.add(controller)
    return controller
  }

  function finishActionController(controller: AbortController) {
    actionControllers.delete(controller)
  }

  function abortAllActions() {
    for (const controller of actionControllers) controller.abort()
    actionControllers.clear()
  }

  function abortRequest() {
    request?.abort()
  }

  function syncAttention(previous: Inbox, nextUnread: number): number | undefined {
    if (!previous.quiet_active) return undefined
    return Math.min(previous.attention_count ?? 0, nextUnread)
  }

  function applyItemReadState(current: Inbox, id: string, read: boolean, stamp: string): Inbox {
    const row = current.items.find((item) => item.id === id)
    if (!row) return current
    const wasUnread = row.read_at === null
    if (wasUnread === !read) return current
    const nextUnread = Math.max(0, current.unread_count + (read ? -1 : 1))
    const nextReadAt = read ? stamp : null
    const nextItems = current.items.map((item) => (item.id === id ? { ...item, read_at: nextReadAt } : item))
    return {
      ...current,
      items: nextItems,
      unread_count: nextUnread,
      attention_count: syncAttention(current, nextUnread),
    }
  }

  async function markIds(ids: readonly string[], read: boolean) {
    const client = options.getClient()
    const current = inbox.value
    const actor = options.getSession()
    if (!client || !current || !actor || busy.value || !ids.length) return
    const controller = startActionController()
    const { signal } = controller
    const previous = current
    const idSet = new Set(ids)
    const stamp = new Date().toISOString()
    let delta = 0
    const nextItems = current.items.map((item) => {
      if (!idSet.has(item.id)) return item
      const wasUnread = item.read_at === null
      if (wasUnread && read) delta--
      else if (!wasUnread && !read) delta++
      return { ...item, read_at: read ? stamp : null }
    })
    const nextUnread = Math.max(0, current.unread_count + delta)
    inbox.value = {
      ...current,
      items: nextItems,
      unread_count: nextUnread,
      attention_count: syncAttention(current, nextUnread),
    }
    options.unreadStore.syncUnreadCount(nextUnread)
    for (const id of ids) options.unreadStore.syncItemReadState(id, read ? stamp : null)
    options.clearSelection()
    busy.value = true
    actionError.value = ''
    try {
      for (let offset = 0; offset < ids.length; offset += 100) {
        const chunk = ids.slice(offset, offset + 100)
        await sessionRequest(
          client,
          actor,
          'mark_notifications',
          { p_ids: chunk, p_all_before: null, p_read: read },
          signal,
        )
        if (signal.aborted) return
      }
      options.toast.add({
        title: read ? 'Als gelesen markiert' : 'Als ungelesen markiert',
        description: `${ids.length} Benachrichtigung(en) aktualisiert.`,
        color: 'success',
      })
    } catch (reason) {
      if (signal.aborted) return
      if (accessDenied(reason)) {
        inbox.value = undefined
        options.unreadStore.syncUnreadCount(0)
        options.clearSelection()
        failure.value = 'denied'
      } else {
        inbox.value = previous
        options.unreadStore.syncUnreadCount(previous.unread_count)
        for (const id of ids) {
          const prevItem = previous.items.find((row) => row.id === id)
          if (prevItem) options.unreadStore.syncItemReadState(id, prevItem.read_at)
        }
        const message = 'Aktion nicht bestätigt. Bitte den aktuellen Stand prüfen.'
        actionError.value = message
        options.toast.add({ title: 'Aktion fehlgeschlagen', description: message, color: 'error' })
      }
    } finally {
      finishActionController(controller)
      if (!signal.aborted) busy.value = false
    }
  }

  async function markOnOpen(id: string) {
    const client = options.getClient()
    const current = inbox.value
    const actor = options.getSession()
    if (!client || !current || !actor) return
    const row = current.items.find((item) => item.id === id)
    if (!row || row.read_at !== null) return
    const stamp = new Date().toISOString()
    const optimistic = applyItemReadState(current, id, true, stamp)
    inbox.value = optimistic
    options.unreadStore.syncUnreadCount(optimistic.unread_count)
    options.unreadStore.syncItemReadState(id, stamp)
    try {
      await sessionRequest(
        client,
        actor,
        'mark_notifications',
        { p_ids: [id], p_all_before: null, p_read: true },
        abortSignalTimeout(10_000),
      )
    } catch {
      /* Navigation already started; next poll reconciles server state. */
    }
  }

  async function act(change: NotificationAction) {
    const client = options.getClient()
    const current = inbox.value
    const actor = options.getSession()
    if (!client || !current || !actor || busy.value) return
    const controller = startActionController()
    const { signal } = controller
    actionError.value = ''

    if (change.action === 'mark') {
      const target = current.items.find((item) => item.id === change.id)
      if (!target) {
        finishActionController(controller)
        return
      }
      const nextRead = !target.read_at
      const stamp = new Date().toISOString()
      const previous = current
      const optimistic = applyItemReadState(current, change.id, nextRead, stamp)
      inbox.value = optimistic
      options.unreadStore.syncUnreadCount(optimistic.unread_count)
      options.unreadStore.syncItemReadState(change.id, nextRead ? stamp : null)
      try {
        await notificationAction(
          createScopedSessionRpc(client, actor, signal),
          previous,
          options.getIsInternal(),
          change,
        )
      } catch (reason) {
        if (signal.aborted) return
        if (accessDenied(reason)) {
          inbox.value = undefined
          options.unreadStore.syncUnreadCount(0)
          options.clearSelection()
          failure.value = 'denied'
        } else {
          inbox.value = previous
          options.unreadStore.syncUnreadCount(previous.unread_count)
          options.unreadStore.syncItemReadState(change.id, target.read_at)
          const message = 'Aktion nicht bestätigt. Bitte den aktuellen Stand prüfen.'
          actionError.value = message
          options.toast.add({ title: 'Aktion fehlgeschlagen', description: message, color: 'error' })
        }
      } finally {
        finishActionController(controller)
      }
      return
    }

    if (change.action === 'read-all') {
      const previous = current
      const cutoff = current.as_of
      confirm.value = false
      inbox.value = {
        ...current,
        items: unreadOnly.value
          ? []
          : current.items.map((item) => (item.read_at ? item : { ...item, read_at: cutoff })),
        more: unreadOnly.value ? false : current.more,
        unread_count: 0,
        attention_count: current.quiet_active ? 0 : undefined,
      }
      options.unreadStore.syncAllReadState(cutoff)
      options.clearSelection()
      busy.value = true
      try {
        await notificationAction(
          createScopedSessionRpc(client, actor, signal),
          previous,
          options.getIsInternal(),
          change,
        )
        options.toast.add({
          title: 'Alle als gelesen markiert',
          description: `${previous.unread_count} Benachrichtigung(en) aktualisiert.`,
          color: 'success',
        })
      } catch (reason) {
        if (signal.aborted) return
        if (accessDenied(reason)) {
          inbox.value = undefined
          options.unreadStore.syncUnreadCount(0)
          options.clearSelection()
          failure.value = 'denied'
        } else {
          inbox.value = previous
          options.unreadStore.syncUnreadCount(previous.unread_count)
          void options.unreadStore.refresh({ force: true })
          const message = 'Aktion nicht bestätigt. Bitte den aktuellen Stand prüfen.'
          actionError.value = message
          options.toast.add({ title: 'Aktion fehlgeschlagen', description: message, color: 'error' })
        }
      } finally {
        finishActionController(controller)
        if (!signal.aborted) busy.value = false
      }
      return
    }

    busy.value = true
    try {
      await notificationAction(
        createScopedSessionRpc(client, actor, signal),
        current,
        options.getIsInternal(),
        change,
      )
      options.clearSelection()
      if (change.action === 'appeal') {
        options.toast.add({ title: 'Einspruch gesendet', color: 'success' })
      }
      if (!signal.aborted) await load()
    } catch (reason) {
      if (signal.aborted) return
      if (accessDenied(reason)) {
        inbox.value = undefined
        options.unreadStore.syncUnreadCount(0)
        options.clearSelection()
        failure.value = 'denied'
      } else {
        const message = 'Aktion nicht bestätigt. Bitte den aktuellen Stand prüfen.'
        actionError.value = message
        options.toast.add({ title: 'Aktion fehlgeschlagen', description: message, color: 'error' })
      }
    } finally {
      finishActionController(controller)
      if (!signal.aborted) busy.value = false
    }
  }

  function toggleUnread() {
    unreadOnly.value = !unreadOnly.value
    options.clearSelection()
    void load()
  }

  function offline() {
    request?.abort()
    inbox.value = undefined
    options.clearSelection()
    failure.value = 'unavailable'
    loading.value = false
    busy.value = false
  }

  async function load(append = false) {
    confirm.value = false
    actionError.value = ''
    if (!append) options.clearSelection()
    request?.abort()
    const { signal } = (request = new AbortController())
    const client = options.getClient()
    const actor = options.getSession()
    const previous = append ? inbox.value : undefined
    inbox.value = previous
    loading.value = false
    busy.value = false
    if (!client || !actor) {
      inbox.value = undefined
      options.unreadStore.syncUnreadCount(0)
      failure.value = 'denied'
      return
    }
    if (!navigator.onLine) return offline()
    failure.value = undefined
    loading.value = true
    busy.value = true
    try {
      const [page, timeZone] = await Promise.all([
        readNotifications(client, actor, signal, unreadOnly.value, previous),
        previous
          ? zone.value
          : fetchPortalQuery(
              {
                userId: actor.user.id,
                key: 'notifications:tz',
                ttlMs: 5 * 60_000,
                signal,
              },
              (reqSignal) =>
                readProfile(client, actor, reqSignal)
                  .then((row) => row.time_zone)
                  .catch(() => null),
            ),
      ])
      if (signal.aborted) return
      zone.value = notificationZone(timeZone)
      inbox.value = page
      options.unreadStore.syncAsOf(page.as_of)
      options.unreadStore.syncUnreadCount(page.unread_count)
    } catch (error) {
      if (signal.aborted) return
      inbox.value = undefined
      const denied = error instanceof Error && ['inbox_denied', 'session_changed'].includes(error.message)
      if (denied) options.unreadStore.syncUnreadCount(0)
      failure.value = denied ? 'denied' : 'unavailable'
    } finally {
      if (!signal.aborted) {
        loading.value = false
        busy.value = false
      }
    }
  }

  function applyUnreadMutation(event: UnreadMutationEvent | null | undefined) {
    const current = inbox.value
    if (!event || !current || event.actorId !== options.getSession()?.user.id) return
    if (event.kind === 'all' && event.cutoff) {
      inbox.value = {
        ...current,
        items: unreadOnly.value
          ? []
          : current.items.map((item) => (item.read_at ? item : { ...item, read_at: event.cutoff! })),
        more: unreadOnly.value ? false : current.more,
        unread_count: 0,
        attention_count: current.quiet_active ? 0 : undefined,
      }
      options.clearSelection()
      return
    }
    if (event.kind === 'item' && event.id) {
      const target = current.items.find((item) => item.id === event.id)
      if (!target) return
      const nextRead = event.readAt !== null && event.readAt !== undefined
      if (target.read_at === event.readAt) return
      const wasUnread = target.read_at === null
      const nextUnread =
        wasUnread && nextRead
          ? Math.max(0, current.unread_count - 1)
          : !wasUnread && !nextRead
            ? current.unread_count + 1
            : current.unread_count
      const nextItems =
        nextRead && unreadOnly.value
          ? current.items.filter((item) => item.id !== event.id)
          : current.items.map((item) =>
              item.id === event.id ? { ...item, read_at: event.readAt ?? null } : item,
            )
      inbox.value = {
        ...current,
        items: nextItems,
        unread_count: nextUnread,
        attention_count: syncAttention(current, nextUnread),
      }
    }
  }

  return {
    inbox,
    zone,
    unreadOnly,
    loading,
    busy,
    failure,
    confirm,
    actionError,
    abortRequest,
    abortAllActions,
    markIds,
    markOnOpen,
    act,
    toggleUnread,
    offline,
    load,
    applyUnreadMutation,
  }
}
