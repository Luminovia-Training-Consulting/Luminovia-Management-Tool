<script setup lang="ts">
import { useInstallation } from '~/composables/useInstallation'
import { sessionRequest } from '~/lib/order-request'
import { notificationAction, type NotificationAction } from '~/lib/notification-actions'
import { accessDenied } from '~/lib/scoped-rpc'
import { computed, onMounted, onUnmounted, ref, shallowRef, watch } from 'vue'
import { RefreshCw } from 'lucide-vue-next'
import SearchField from '~/components/atoms/SearchField.vue'
import NotificationRow from '~/components/molecules/NotificationRow.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { notificationGroups, notificationZone, readNotifications, type Inbox } from '~/lib/notifications'
import { readProfile } from '~/lib/profile'

const { capabilities } = useInstallation()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const inbox = shallowRef<Inbox>()
const query = ref('')
const zone = ref(notificationZone())
const unreadOnly = ref(false)
const busy = ref(false)
const failure = ref<'denied' | 'unavailable'>()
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

const confirm = ref(false),
  actionError = ref('')
async function act(change: NotificationAction) {
  const current = inbox.value,
    actor = session.value,
    signal = request?.signal
  if (!client || !current || !actor || !signal || busy.value || signal.aborted) return
  busy.value = true
  actionError.value = ''
  try {
    await notificationAction(
      (name, args) => sessionRequest(client, actor, name, args, signal),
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
  <Card class="space-y-5">
    <header class="flex flex-wrap items-center justify-between gap-3">
      <div>
        <h2 class="text-lg font-semibold">Benachrichtigungen</h2>
        <p v-if="inbox" role="status" class="text-sm text-muted-foreground">
          {{ inbox.unread_count }} ungelesen · {{ zone }}
          <span v-if="inbox.quiet_active"> · Ruhezeit aktiv, davon {{ inbox.attention_count }} dringend</span>
        </p>
      </div>
      <Button variant="outline" :disabled="busy" @click="load()"
        ><RefreshCw aria-hidden="true" />Aktualisieren</Button
      >
    </header>
    <div class="flex flex-wrap items-center gap-2">
      <SearchField
        v-model="query"
        class="min-w-0 flex-1 basis-56"
        label="Geladene Benachrichtigungen durchsuchen"
        placeholder="Geladene Nachrichten durchsuchen"
      />
      <Button variant="secondary" :aria-pressed="unreadOnly" :disabled="busy" @click="toggleUnread">
        {{ unreadOnly ? 'Alle anzeigen' : 'Nur ungelesene' }}
      </Button>
    </div>
    <div v-if="inbox" class="flex flex-wrap gap-2">
      <Button variant="outline" :disabled="busy" @click="act({ action: 'refresh' })"
        >Erinnerungen abrufen</Button
      >
      <Button v-if="inbox.unread_count && !confirm" variant="outline" :disabled="busy" @click="confirm = true"
        >Alle als gelesen markieren</Button
      >
      <template v-if="confirm"
        ><Button :disabled="busy" @click="act({ action: 'read-all' })"
          >Alle {{ inbox.unread_count }} bestätigen</Button
        ><Button :disabled="busy" variant="ghost" @click="confirm = false">Abbrechen</Button></template
      >
    </div>
    <p v-if="actionError" role="alert">{{ actionError }}</p>
    <AsyncState v-if="failure" :state="failure" @retry="load()" />
    <template v-else-if="inbox">
      <AsyncState
        v-if="!groups.length"
        state="empty"
        :message="
          query.trim()
            ? 'Keine Treffer in den geladenen Nachrichten.'
            : unreadOnly
              ? 'Keine ungelesenen Nachrichten.'
              : 'Keine Benachrichtigungen.'
        "
      />
      <section v-for="group in groups" :key="group.label">
        <h3 class="text-sm font-semibold text-muted-foreground">{{ group.label }}</h3>
        <ul class="divide-y">
          <NotificationRow
            v-for="row in group.rows"
            :key="row.item.id"
            :item="row.item"
            :time="row.time"
            :internal="capabilities?.edition === 'internal'"
            :busy="busy"
            @action="act"
          />
        </ul>
      </section>
      <Button v-if="inbox.more" variant="outline" :disabled="busy" @click="load(true)">Weitere laden</Button>
    </template>
    <AsyncState v-if="busy" state="loading" />
  </Card>
</template>
