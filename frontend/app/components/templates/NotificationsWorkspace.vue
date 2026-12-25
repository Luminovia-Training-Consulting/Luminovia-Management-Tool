<script setup lang="ts">
import { useToast } from '#imports'
import { computed, onMounted, onUnmounted, ref, shallowRef, watch } from 'vue'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSelection } from '~/composables/useSelection'
import { useUnreadNotifications } from '~/composables/useUnreadNotifications'
import { createScopedSessionRpc, sessionRequest } from '~/lib/order-request'
import { notificationAction, type NotificationAction } from '~/lib/notification-actions'
import { accessDenied } from '~/lib/scoped-rpc'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { getDateTimeFormatter } from '~/lib/format-cache'
import { notificationGroups, notificationZone, readNotifications, type Inbox } from '~/lib/notifications'
import { readProfile } from '~/lib/profile'
import { fetchPortalQuery } from '~/lib/query-client'
import { portalCardClass } from '~/lib/tones'
import AsyncState from '~/components/molecules/AsyncState.vue'
import NotificationToolbar from '~/components/organisms/NotificationToolbar.vue'
import NotificationGroupList from '~/components/organisms/NotificationGroupList.vue'
import { abortSignalTimeout } from '~/lib/abort-signal'

type CategoryId = 'all' | 'jobs' | 'chat' | 'forum' | 'invoices' | 'reminders' | 'events' | 'other'

const categoryLabels: Record<CategoryId, string> = {
  all: 'Alle',
  jobs: 'Aufträge',
  chat: 'Chat',
  forum: 'Forum',
  invoices: 'Rechnungen',
  reminders: 'Erinnerungen',
  events: 'Termine',
  other: 'Sonstige',
}

function classifyKind(kind?: string): Exclude<CategoryId, 'all'> {
  const key = (kind ?? '').toLowerCase()
  if (!key) return 'other'
  if (key.startsWith('chat')) return 'chat'
  if (key.startsWith('forum')) return 'forum'
  if (key.startsWith('invoice')) return 'invoices'
  if (
    key.startsWith('job') ||
    key.startsWith('assignment') ||
    key.startsWith('appeal') ||
    key.startsWith('claim')
  ) {
    return 'jobs'
  }
  if (key.startsWith('reminder') || key.startsWith('course') || key.startsWith('session')) return 'reminders'
  if (key.startsWith('event') || key.startsWith('calendar')) return 'events'
  return 'other'
}

const toast = useToast()
const selection = useSelection()
const { capabilities } = useInstallation()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const unreadStore = useUnreadNotifications()
const inbox = shallowRef<Inbox>()
const selectedIds = computed(() => selection.selectedSet.value)
const activeCategory = ref<CategoryId>('all')
const query = ref('')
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

const categories = computed(() => {
  const current = inbox.value
  if (!current || !current.items.length) return []
  const sourceItems = unreadOnly.value ? current.items.filter((item) => item.read_at === null) : current.items
  if (!sourceItems.length) return []
  const counts = new Map<Exclude<CategoryId, 'all'>, number>()
  for (const item of sourceItems) {
    const bucket = classifyKind(item.kind)
    counts.set(bucket, (counts.get(bucket) ?? 0) + 1)
  }
  if (counts.size < 2 && activeCategory.value === 'all') return []
  const chips: { id: CategoryId; label: string; count: number }[] = [
    { id: 'all', label: categoryLabels.all, count: sourceItems.length },
  ]
  const order: Exclude<CategoryId, 'all'>[] = [
    'jobs',
    'chat',
    'forum',
    'invoices',
    'reminders',
    'events',
    'other',
  ]
  for (const id of order) {
    const count = counts.get(id)
    if (count) chips.push({ id, label: categoryLabels[id], count })
  }
  return chips
})

const visibleItems = computed(() => {
  const current = inbox.value
  if (!current) return []
  const text = query.value.trim().toLocaleLowerCase('de')
  return current.items.filter((item) => {
    const category = classifyKind(item.kind)
    if (activeCategory.value !== 'all' && category !== activeCategory.value) return false
    if (unreadOnly.value && item.read_at !== null) return false
    if (!text) return true
    return (
      item.title.toLocaleLowerCase('de').includes(text) ||
      categoryLabels[category].toLocaleLowerCase('de').includes(text) ||
      (item.kind ?? '').toLocaleLowerCase('de').includes(text)
    )
  })
})

const unreadVisibleCount = computed(() => visibleItems.value.filter((item) => item.read_at === null).length)
const unreadCategoryIds = computed(() => {
  if (activeCategory.value === 'all' || !inbox.value) return []
  return inbox.value.items
    .filter((item) => classifyKind(item.kind) === activeCategory.value && item.read_at === null)
    .map((item) => item.id)
})

const groups = computed(() => {
  const current = inbox.value
  if (!current) return []
  return notificationGroups(visibleItems.value, current.as_of, zone.value)
})

const allLoadedSelected = computed(
  () => visibleItems.value.length > 0 && visibleItems.value.every((item) => selectedIds.value.has(item.id)),
)

const emptyMessage = computed(() =>
  query.value.trim() || activeCategory.value !== 'all'
    ? 'Keine Treffer in den geladenen Nachrichten.'
    : unreadOnly.value
      ? 'Keine ungelesenen Nachrichten.'
      : 'Keine Benachrichtigungen.',
)

watch([activeCategory, query], () => {
  if (!selection.count.value) return
  const valid = new Set(visibleItems.value.map((item) => item.id))
  const next = selection.selected.value.filter((id) => valid.has(id))
  if (next.length !== selection.count.value) selection.setAll(next)
})

function toggleSelect(id: string, shiftKey = false) {
  selection.toggle(id, {
    shiftKey,
    orderedIds: visibleItems.value.map((item) => item.id),
  })
}

function selectAllLoaded() {
  selection.setAll(visibleItems.value.map((item) => item.id))
}

function selectUnreadLoaded() {
  selection.setAll(visibleItems.value.filter((item) => item.read_at === null).map((item) => item.id))
}

function clearSelection() {
  selection.clear()
}

function exportTargets() {
  const selected = visibleItems.value.filter((item) => selectedIds.value.has(item.id))
  return selected.length ? selected : visibleItems.value
}

function exportCsv() {
  const rows = exportTargets()
  if (!rows.length) return
  const formatter = getDateTimeFormatter('de-DE', {
    timeZone: zone.value,
    dateStyle: 'medium',
    timeStyle: 'short',
  })
  downloadCsv(
    'benachrichtigungen.csv',
    ['ID', 'Titel', 'Kategorie', 'Status', 'Erstellt am', 'Ziel'],
    rows.map((item) => [
      item.id,
      item.title,
      categoryLabels[classifyKind(item.kind)],
      item.read_at ? 'Gelesen' : 'Ungelesen',
      formatter.format(new Date(item.created_at)),
      'href' in item && item.href ? item.href : '',
    ]),
  )
}

function exportJson() {
  const rows = exportTargets()
  if (!rows.length) return
  const payload = rows.map((item) => ({
    id: item.id,
    title: item.title,
    category: categoryLabels[classifyKind(item.kind)],
    kind: item.kind ?? null,
    status: item.read_at ? 'read' : 'unread',
    read_at: item.read_at,
    created_at: item.created_at,
    href: 'href' in item && item.href ? item.href : null,
  }))
  saveBlob(
    new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json;charset=utf-8' }),
    'benachrichtigungen.json',
  )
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
  const current = inbox.value
  const actor = session.value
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
  unreadStore.syncUnreadCount(nextUnread)
  for (const id of ids) unreadStore.syncItemReadState(id, read ? stamp : null)
  clearSelection()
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
    toast.add({
      title: read ? 'Als gelesen markiert' : 'Als ungelesen markiert',
      description: `${ids.length} Benachrichtigung(en) aktualisiert.`,
      color: 'success',
    })
  } catch (reason) {
    if (signal.aborted) return
    if (accessDenied(reason)) {
      inbox.value = undefined
      unreadStore.syncUnreadCount(0)
      clearSelection()
      failure.value = 'denied'
    } else {
      inbox.value = previous
      unreadStore.syncUnreadCount(previous.unread_count)
      for (const id of ids) {
        const prevItem = previous.items.find((row) => row.id === id)
        if (prevItem) unreadStore.syncItemReadState(id, prevItem.read_at)
      }
      const message = 'Aktion nicht bestätigt. Bitte den aktuellen Stand prüfen.'
      actionError.value = message
      toast.add({ title: 'Aktion fehlgeschlagen', description: message, color: 'error' })
    }
  } finally {
    finishActionController(controller)
    if (!signal.aborted) busy.value = false
  }
}

async function bulkMark(read: boolean) {
  const visibleIds = new Set(visibleItems.value.map((item) => item.id))
  const ids = [...selectedIds.value].filter((id) => visibleIds.has(id))
  await markIds(ids, read)
}

async function markCategoryRead() {
  if (!unreadCategoryIds.value.length) return
  await markIds(unreadCategoryIds.value, true)
}

async function markOnOpen(id: string) {
  const current = inbox.value
  const actor = session.value
  if (!client || !current || !actor) return
  const row = current.items.find((item) => item.id === id)
  if (!row || row.read_at !== null) return
  const stamp = new Date().toISOString()
  const optimistic = applyItemReadState(current, id, true, stamp)
  inbox.value = optimistic
  unreadStore.syncUnreadCount(optimistic.unread_count)
  unreadStore.syncItemReadState(id, stamp)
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
  const current = inbox.value
  const actor = session.value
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
    unreadStore.syncUnreadCount(optimistic.unread_count)
    unreadStore.syncItemReadState(change.id, nextRead ? stamp : null)
    try {
      await notificationAction(
        createScopedSessionRpc(client, actor, signal),
        previous,
        capabilities.value?.edition === 'internal',
        change,
      )
    } catch (reason) {
      if (signal.aborted) return
      if (accessDenied(reason)) {
        inbox.value = undefined
        unreadStore.syncUnreadCount(0)
        clearSelection()
        failure.value = 'denied'
      } else {
        inbox.value = previous
        unreadStore.syncUnreadCount(previous.unread_count)
        unreadStore.syncItemReadState(change.id, target.read_at)
        const message = 'Aktion nicht bestätigt. Bitte den aktuellen Stand prüfen.'
        actionError.value = message
        toast.add({ title: 'Aktion fehlgeschlagen', description: message, color: 'error' })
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
    unreadStore.syncAllReadState(cutoff)
    clearSelection()
    busy.value = true
    try {
      await notificationAction(
        createScopedSessionRpc(client, actor, signal),
        previous,
        capabilities.value?.edition === 'internal',
        change,
      )
      toast.add({
        title: 'Alle als gelesen markiert',
        description: `${previous.unread_count} Benachrichtigung(en) aktualisiert.`,
        color: 'success',
      })
    } catch (reason) {
      if (signal.aborted) return
      if (accessDenied(reason)) {
        inbox.value = undefined
        unreadStore.syncUnreadCount(0)
        clearSelection()
        failure.value = 'denied'
      } else {
        inbox.value = previous
        unreadStore.syncUnreadCount(previous.unread_count)
        void unreadStore.refresh({ force: true })
        const message = 'Aktion nicht bestätigt. Bitte den aktuellen Stand prüfen.'
        actionError.value = message
        toast.add({ title: 'Aktion fehlgeschlagen', description: message, color: 'error' })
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
      capabilities.value?.edition === 'internal',
      change,
    )
    clearSelection()
    if (change.action === 'appeal') {
      toast.add({ title: 'Einspruch gesendet', color: 'success' })
    }
    if (!signal.aborted) await load()
  } catch (reason) {
    if (signal.aborted) return
    if (accessDenied(reason)) {
      inbox.value = undefined
      unreadStore.syncUnreadCount(0)
      clearSelection()
      failure.value = 'denied'
    } else {
      const message = 'Aktion nicht bestätigt. Bitte den aktuellen Stand prüfen.'
      actionError.value = message
      toast.add({ title: 'Aktion fehlgeschlagen', description: message, color: 'error' })
    }
  } finally {
    finishActionController(controller)
    if (!signal.aborted) busy.value = false
  }
}

function toggleUnread() {
  unreadOnly.value = !unreadOnly.value
  clearSelection()
  void load()
}

function offline() {
  request?.abort()
  inbox.value = undefined
  clearSelection()
  failure.value = 'unavailable'
  loading.value = false
  busy.value = false
}

async function load(append = false) {
  confirm.value = false
  actionError.value = ''
  if (!append) clearSelection()
  request?.abort()
  const { signal } = (request = new AbortController())
  const actor = session.value
  const previous = append ? inbox.value : undefined
  inbox.value = previous
  loading.value = false
  busy.value = false
  if (!client || !actor) {
    inbox.value = undefined
    unreadStore.syncUnreadCount(0)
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
    unreadStore.syncAsOf(page.as_of)
    unreadStore.syncUnreadCount(page.unread_count)
  } catch (error) {
    if (signal.aborted) return
    inbox.value = undefined
    const denied = error instanceof Error && ['inbox_denied', 'session_changed'].includes(error.message)
    if (denied) unreadStore.syncUnreadCount(0)
    failure.value = denied ? 'denied' : 'unavailable'
  } finally {
    if (!signal.aborted) {
      loading.value = false
      busy.value = false
    }
  }
}

watch(unreadStore.lastMutation, (event) => {
  const current = inbox.value
  if (!event || !current || event.actorId !== session.value?.user.id) return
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
    clearSelection()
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
})

watch(
  [() => session.value?.user.id ?? '', () => permissions.value.join(',')],
  () => {
    abortAllActions()
    query.value = ''
    activeCategory.value = 'all'
    unreadOnly.value = false
    clearSelection()
    void load()
  },
  { immediate: true, flush: 'sync' },
)
onMounted(() => window.addEventListener('offline', offline))
onUnmounted(() => {
  request?.abort()
  abortAllActions()
  window.removeEventListener('offline', offline)
})
</script>
<template>
  <div class="space-y-4">
    <nav aria-label="Mitteilungen" class="flex flex-wrap items-center justify-end gap-2">
      <UButton
        v-if="!capabilities?.academy"
        to="/announcements"
        color="neutral"
        variant="outline"
        icon="i-lucide-megaphone"
        class="rounded-full"
      >
        Ankündigungen
      </UButton>
      <UButton
        to="/settings"
        color="neutral"
        variant="outline"
        icon="i-lucide-settings-2"
        class="rounded-full"
      >
        Einstellungen
      </UButton>
    </nav>
    <UCard
      :class="[portalCardClass({ accent: 'peach' }), 'overflow-hidden rounded-2xl']"
      :ui="{ body: 'p-0 sm:p-0' }"
    >
      <NotificationToolbar
        v-model:query="query"
        v-model:confirm="confirm"
        :inbox="inbox"
        :zone="zone"
        :unread-only="unreadOnly"
        :busy="busy"
        :loaded-count="visibleItems.length"
        :unread-loaded-count="unreadVisibleCount"
        :selected-count="selectedIds.size"
        :all-loaded-selected="allLoadedSelected"
        @refresh="load()"
        @toggle-unread="toggleUnread"
        @select-all="selectAllLoaded"
        @select-unread="selectUnreadLoaded"
        @clear-selection="clearSelection"
        @bulk-mark="bulkMark"
        @export-csv="exportCsv"
        @export-json="exportJson"
        @action="act"
      />
      <div class="space-y-5 p-3.5 sm:p-5">
        <div
          v-if="categories.length"
          role="group"
          aria-label="Kategorien filtern"
          class="flex flex-wrap items-center gap-2"
        >
          <UButton
            v-for="chip in categories"
            :key="chip.id"
            type="button"
            size="sm"
            class="rounded-full"
            :color="activeCategory === chip.id ? 'primary' : 'neutral'"
            :variant="activeCategory === chip.id ? 'soft' : 'outline'"
            :aria-pressed="activeCategory === chip.id"
            @click="activeCategory = chip.id"
          >
            {{ chip.label }}
            <span class="text-xs opacity-75 tabular-nums">{{ chip.count }}</span>
          </UButton>
          <UButton
            v-if="activeCategory !== 'all' && unreadCategoryIds.length"
            type="button"
            size="sm"
            class="rounded-full"
            color="neutral"
            variant="soft"
            :disabled="busy"
            @click="markCategoryRead"
          >
            Kategorie als gelesen markieren ({{ unreadCategoryIds.length }})
          </UButton>
        </div>
        <UAlert v-if="actionError" color="error" variant="subtle" role="alert" :description="actionError" />
        <AsyncState v-if="failure" :state="failure" @retry="load()" />
        <NotificationGroupList
          v-else-if="inbox"
          :groups="groups"
          :empty-message="emptyMessage"
          :internal="capabilities?.edition === 'internal'"
          :busy="busy"
          :has-more="inbox.more"
          :selected-ids="selectedIds"
          @toggle-select="toggleSelect"
          @action="act"
          @open="markOnOpen"
          @load-more="load(true)"
        />
        <AsyncState v-if="loading" state="loading" variant="rows" :count="inbox ? 2 : 4" />
      </div>
    </UCard>
  </div>
</template>
