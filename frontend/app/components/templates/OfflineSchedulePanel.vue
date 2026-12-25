<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { formatDateTimeDe } from '~/lib/format-cache'
import {
  clearOfflineSchedule,
  isOfflineStorageAvailable,
  offlineScheduleRevision,
  readOfflineSchedule,
  refreshOfflineSchedule,
  subscribeOfflineSchedule,
  synchronizeOfflineScheduleActor,
  type OfflineScheduleSnapshot,
} from '~/lib/offline-schedule'

const props = defineProps<{ actor: string; zone: string; embedded?: boolean }>()

const client = usePortal()
const { session, permissions } = usePortalAuth()
const storageAvailable = ref(isOfflineStorageAvailable())
const online = ref(typeof navigator === 'undefined' ? true : navigator.onLine !== false)
const revision = ref(offlineScheduleRevision())
const loading = ref(true)
const saving = ref(false)
const clearing = ref(false)
const savedNotice = ref(false)
const errorMessage = ref('')
const snapshot = shallowRef<OfflineScheduleSnapshot | null>(null)
let expiryTimer: ReturnType<typeof setTimeout> | undefined
let unsubscribe: (() => void) | undefined
let requestController: AbortController | undefined

const expiringSoon = computed(() =>
  Boolean(snapshot.value && Date.parse(snapshot.value.expires_at) - Date.now() < 86_400_000),
)

function formatInstant(value: string, timeZone: string): string {
  try {
    return formatDateTimeDe(value, timeZone)
  } catch {
    return formatDateTimeDe(value)
  }
}

function scheduleExpiryCheck(current: OfflineScheduleSnapshot | null) {
  if (expiryTimer !== undefined) clearTimeout(expiryTimer)
  expiryTimer = undefined
  if (!current) return
  const delay = Math.min(Math.max(0, Date.parse(current.expires_at) - Date.now()), 2_147_483_647)
  expiryTimer = setTimeout(() => void loadSnapshot(), delay)
}

async function loadSnapshot() {
  loading.value = true
  try {
    const result = await readOfflineSchedule(props.actor)
    snapshot.value = result
    scheduleExpiryCheck(result)
  } finally {
    loading.value = false
  }
}

async function handleSave() {
  if (!online.value || !storageAvailable.value || !client || !session.value || saving.value) return
  requestController?.abort()
  const active = new AbortController()
  requestController = active
  saving.value = true
  savedNotice.value = false
  errorMessage.value = ''
  try {
    const result = await refreshOfflineSchedule({
      client,
      session: session.value,
      permissions: permissions.value,
      signal: active.signal,
    })
    if (active.signal.aborted) return
    snapshot.value = result
    scheduleExpiryCheck(result)
    savedNotice.value = true
  } catch {
    if (!active.signal.aborted) errorMessage.value = 'Die Offline-Vorschau konnte nicht gespeichert werden.'
  } finally {
    if (requestController === active) saving.value = false
  }
}

async function handleClear() {
  if (clearing.value) return
  requestController?.abort()
  clearing.value = true
  savedNotice.value = false
  errorMessage.value = ''
  try {
    await clearOfflineSchedule()
    snapshot.value = null
    scheduleExpiryCheck(null)
  } catch {
    errorMessage.value = 'Die Offline-Vorschau konnte nicht gelöscht werden.'
  } finally {
    clearing.value = false
  }
}

const updateOnline = () => {
  online.value = typeof navigator === 'undefined' ? true : navigator.onLine !== false
}

watch(
  [() => props.actor, revision],
  async ([actor], previous) => {
    if (previous && previous[0] !== actor) {
      snapshot.value = null
      savedNotice.value = false
      errorMessage.value = ''
      await synchronizeOfflineScheduleActor(actor)
    }
    await loadSnapshot()
  },
  { immediate: true },
)

onMounted(() => {
  storageAvailable.value = isOfflineStorageAvailable()
  updateOnline()
  window.addEventListener('online', updateOnline)
  window.addEventListener('offline', updateOnline)
  unsubscribe = subscribeOfflineSchedule(() => (revision.value = offlineScheduleRevision()))
})

onBeforeUnmount(() => {
  requestController?.abort()
  if (expiryTimer !== undefined) clearTimeout(expiryTimer)
  unsubscribe?.()
  if (typeof window !== 'undefined') {
    window.removeEventListener('online', updateOnline)
    window.removeEventListener('offline', updateOnline)
  }
})
</script>
<template>
  <section class="grid min-w-0 gap-4 text-sm" aria-label="Unterrichtsplan offline bereithalten">
    <p class="text-muted">
      Speichere ausdrücklich eine reduzierte Vorschau deiner nächsten 30 Tage (nur Unterrichtstitel, Zeiten
      und Zeitzonen, maximal sieben Tage gültig). Private Termine, Links, Kontakte, Dateien, Honorare und
      Nachrichten werden nicht gespeichert.
    </p>
    <UAlert
      v-if="!storageAvailable"
      color="warning"
      variant="subtle"
      role="alert"
      description="In diesem Browser ist kein lokaler Offline-Speicher verfügbar."
    />
    <div class="flex flex-wrap gap-2">
      <UButton
        type="button"
        icon="i-lucide-cloud-download"
        :loading="saving"
        :disabled="!online || !storageAvailable || saving || clearing || !client || !session"
        @click="handleSave"
      >
        {{ snapshot ? 'Vorschau aktualisieren' : 'Unterrichtsplan für offline speichern' }}
      </UButton>
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        icon="i-lucide-trash-2"
        :loading="clearing"
        :disabled="clearing || !snapshot"
        @click="handleClear"
      >
        Offline-Vorschau löschen
      </UButton>
    </div>
    <UAlert
      color="warning"
      variant="subtle"
      description="Gespeicherte Vorschau: Änderungen und Absagen seit dem letzten Abruf fehlen möglicherweise."
    />
    <UAlert
      v-if="savedNotice"
      color="success"
      variant="subtle"
      role="status"
      description="Die reduzierte Offline-Vorschau wurde gespeichert."
    />
    <UAlert v-if="errorMessage" color="error" variant="subtle" role="alert" :description="errorMessage" />
    <AsyncState v-if="loading" state="loading" variant="inline" />
    <p v-else-if="!snapshot" class="text-muted">
      Auf diesem Gerät ist keine gültige Offline-Vorschau für dein Konto gespeichert.
    </p>
    <div v-else class="grid gap-3">
      <div class="flex flex-wrap items-center gap-2">
        <UBadge color="neutral" variant="subtle" icon="i-lucide-clock" class="tabular-nums">
          Gespeichert: {{ formatInstant(snapshot.saved_at, zone) }}
        </UBadge>
        <UBadge
          :color="expiringSoon ? 'warning' : 'success'"
          variant="subtle"
          icon="i-lucide-shield-check"
          class="tabular-nums"
        >
          Gültig bis: {{ formatInstant(snapshot.expires_at, zone) }}
        </UBadge>
      </div>
      <p v-if="!snapshot.items.length" class="text-muted">
        Im gespeicherten Zeitraum sind keine bestätigten Unterrichtstermine enthalten.
      </p>
      <ul v-else class="divide-y divide-hairline rounded-xl border border-hairline bg-default px-3">
        <li
          v-for="(event, idx) in snapshot.items"
          :key="`${event.starts_at}-${idx}`"
          class="grid gap-0.5 py-2.5"
        >
          <strong class="font-medium wrap-anywhere">{{ event.title }}</strong>
          <span class="text-xs text-muted tabular-nums">
            {{ formatInstant(event.starts_at, event.time_zone) }} –
            {{ formatInstant(event.ends_at, event.time_zone) }} · {{ event.time_zone }}
          </span>
        </li>
      </ul>
    </div>
  </section>
</template>
