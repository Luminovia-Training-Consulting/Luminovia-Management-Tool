<script setup lang="ts">
import { useState } from '#app'
import { computed, onMounted, onUnmounted, ref, shallowRef, watch } from 'vue'
import { Megaphone } from 'lucide-vue-next'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { createScopedSessionRpc, sessionRequest } from '~/lib/order-request'
import { notificationAction, type NotificationAction } from '~/lib/notification-actions'
import { accessDenied } from '~/lib/scoped-rpc'
import { notificationGroups, notificationZone, readNotifications, type Inbox } from '~/lib/notifications'
import { readProfile } from '~/lib/profile'
import AsyncState from '~/components/molecules/AsyncState.vue'
import NotificationToolbar from '~/components/organisms/NotificationToolbar.vue'
import NotificationGroupList from '~/components/organisms/NotificationGroupList.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'

const { capabilities } = useInstallation()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const unreadBadge = useState<number>('luminovia-unread-notifications', () => 0)
const inbox = shallowRef<Inbox>()
const selectedIds = shallowRef<ReadonlySet<string>>(new Set())
const query = ref('')
const zone = ref(notificationZone())
const unreadOnly = ref(false)
const busy = ref(false)
const failure = ref<'denied' | 'unavailable'>()
const confirm = ref(false)
const actionError = ref('')
let request: AbortController | undefined

const visibleItems = computed(() => {
  const current = inbox.value
  if (!current) return []
  const text = query.value.trim().toLocaleLowerCase('de')
  return current.items.filter((item) => item.title.toLocaleLowerCase('de').includes(text))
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
  query.value.trim()
    ? 'Keine Treffer in den geladenen Nachrichten.'
    : unreadOnly.value
      ? 'Keine ungelesenen Nachrichten.'
      : 'Keine Benachrichtigungen.',
)

function toggleSelect(id: string) {
  const next = new Set(selectedIds.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  selectedIds.value = next
}

function selectAllLoaded() {
  selectedIds.value = new Set(visibleItems.value.map((item) => item.id))
}

function clearSelection() {
  selectedIds.value = new Set()
}

async function bulkMark(read: boolean) {
  const current = inbox.value
  const actor = session.value
  const signal = request?.signal
  const ids = [...selectedIds.value].filter((id) => current?.items.some((item) => item.id === id))
  if (!client || !current || !actor || !signal || busy.value || signal.aborted || !ids.length) return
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
    clearSelection()
    if (!signal.aborted) await load()
  } catch (reason) {
    if (signal.aborted) return
    if (accessDenied(reason)) {
      inbox.value = undefined
      unreadBadge.value = 0
      clearSelection()
      failure.value = 'denied'
    } else actionError.value = 'Aktion nicht bestätigt. Bitte den aktuellen Stand prüfen.'
  } finally {
    if (!signal.aborted) busy.value = false
  }
}

async function act(change: NotificationAction) {
  const current = inbox.value
  const actor = session.value
  const signal = request?.signal
  if (!client || !current || !actor || !signal || busy.value || signal.aborted) return
  busy.value = true
  actionError.value = ''
  try {
    const activeClient = client
    const activeActor = actor
    const activeSignal = signal
    await notificationAction(
      createScopedSessionRpc(activeClient, activeActor, activeSignal),
      current,
      capabilities.value?.edition === 'internal',
      change,
    )
    clearSelection()
    if (!signal.aborted) await load()
  } catch (reason) {
    if (signal.aborted) return
    if (accessDenied(reason)) {
      inbox.value = undefined
      unreadBadge.value = 0
      clearSelection()
      failure.value = 'denied'
    } else actionError.value = 'Aktion nicht bestätigt. Bitte den aktuellen Stand prüfen.'
  } finally {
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
  busy.value = false
  if (!client || !actor) {
    inbox.value = undefined
    unreadBadge.value = 0
    failure.value = 'denied'
    return
  }
  if (!navigator.onLine) return offline()
  failure.value = undefined
  busy.value = true
  try {
    const [page, timeZone] = await Promise.all([
      readNotifications(client, actor, signal, unreadOnly.value, previous),
      previous
        ? zone.value
        : readProfile(client, actor, signal)
            .then((row) => row.time_zone)
            .catch(() => null),
    ])
    if (signal.aborted) return
    zone.value = notificationZone(timeZone)
    inbox.value = page
    unreadBadge.value = page.unread_count
  } catch (error) {
    if (signal.aborted) return
    inbox.value = undefined
    const denied = error instanceof Error && ['inbox_denied', 'session_changed'].includes(error.message)
    if (denied) unreadBadge.value = 0
    failure.value = denied ? 'denied' : 'unavailable'
  } finally {
    if (!signal.aborted) busy.value = false
  }
}

watch(
  [session, permissions],
  () => {
    query.value = ''
    unreadOnly.value = false
    clearSelection()
    void load()
  },
  { immediate: true, flush: 'sync' },
)
onMounted(() => window.addEventListener('offline', offline))
onUnmounted(() => {
  request?.abort()
  window.removeEventListener('offline', offline)
})
</script>
<template>
  <div class="space-y-4">
    <nav
      v-if="!capabilities?.academy"
      aria-label="Mitteilungen"
      class="flex flex-wrap items-center justify-end gap-2"
    >
      <Button variant="outline" shape="pill" as-child>
        <NuxtLink to="/announcements">
          <Megaphone aria-hidden="true" />
          Ankündigungen
        </NuxtLink>
      </Button>
    </nav>
    <Card accent="peach" class="overflow-hidden rounded-2xl p-0">
      <NotificationToolbar
        v-model:query="query"
        v-model:confirm="confirm"
        :inbox="inbox"
        :zone="zone"
        :unread-only="unreadOnly"
        :busy="busy"
        :loaded-count="visibleItems.length"
        :selected-count="selectedIds.size"
        :all-loaded-selected="allLoadedSelected"
        @refresh="load()"
        @toggle-unread="toggleUnread"
        @select-all="selectAllLoaded"
        @clear-selection="clearSelection"
        @bulk-mark="bulkMark"
        @action="act"
      />
      <div class="space-y-5 p-5">
        <Alert v-if="actionError" tone="destructive">{{ actionError }}</Alert>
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
          @load-more="load(true)"
        />
        <AsyncState v-if="busy" state="loading" />
      </div>
    </Card>
  </div>
</template>
