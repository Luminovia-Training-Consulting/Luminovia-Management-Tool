<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, shallowRef, watch } from 'vue'
import { Megaphone } from 'lucide-vue-next'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { sessionRequest } from '~/lib/order-request'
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
const inbox = shallowRef<Inbox>()
const query = ref('')
const zone = ref(notificationZone())
const unreadOnly = ref(false)
const busy = ref(false)
const failure = ref<'denied' | 'unavailable'>()
const confirm = ref(false)
const actionError = ref('')
let request: AbortController | undefined

const groups = computed(() => {
  const current = inbox.value
  if (!current) return []
  const text = query.value.trim().toLocaleLowerCase('de')
  return notificationGroups(
    current.items.filter((item) => item.title.toLocaleLowerCase('de').includes(text)),
    current.as_of,
    zone.value,
  )
})

const emptyMessage = computed(() =>
  query.value.trim()
    ? 'Keine Treffer in den geladenen Nachrichten.'
    : unreadOnly.value
      ? 'Keine ungelesenen Nachrichten.'
      : 'Keine Benachrichtigungen.',
)

async function act(change: NotificationAction) {
  const current = inbox.value
  const actor = session.value
  const signal = request?.signal
  if (!client || !current || !actor || !signal || busy.value || signal.aborted) return
  busy.value = true
  actionError.value = ''
  try {
    await notificationAction(
      (name, ...args) =>
        sessionRequest(
          client,
          actor,
          name,
          (args[0] ?? {}) as import('~/lib/order-request').SessionRpcArgs<typeof name>,
          signal,
        ),
      current,
      capabilities.value?.edition === 'internal',
      change,
    )
    if (!signal.aborted) await load()
  } catch (reason) {
    if (signal.aborted) return
    if (accessDenied(reason)) {
      inbox.value = undefined
      failure.value = 'denied'
    } else actionError.value = 'Aktion nicht bestätigt. Bitte den aktuellen Stand prüfen.'
  } finally {
    if (!signal.aborted) busy.value = false
  }
}

function toggleUnread() {
  unreadOnly.value = !unreadOnly.value
  void load()
}

function offline() {
  request?.abort()
  inbox.value = undefined
  failure.value = 'unavailable'
  busy.value = false
}

async function load(append = false) {
  confirm.value = false
  actionError.value = ''
  request?.abort()
  const { signal } = (request = new AbortController())
  const actor = session.value
  const previous = append ? inbox.value : undefined
  inbox.value = previous
  busy.value = false
  if (!client || !actor) {
    inbox.value = undefined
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
  } catch (error) {
    if (signal.aborted) return
    inbox.value = undefined
    failure.value =
      error instanceof Error && ['inbox_denied', 'session_changed'].includes(error.message)
        ? 'denied'
        : 'unavailable'
  } finally {
    if (!signal.aborted) busy.value = false
  }
}

watch(
  [session, permissions],
  () => {
    query.value = ''
    unreadOnly.value = false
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
        @refresh="load()"
        @toggle-unread="toggleUnread"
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
          @action="act"
          @load-more="load(true)"
        />
        <AsyncState v-if="busy" state="loading" />
      </div>
    </Card>
  </div>
</template>
