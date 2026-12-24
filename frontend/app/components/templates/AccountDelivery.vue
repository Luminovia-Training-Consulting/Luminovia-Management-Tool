<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import {
  readPreference,
  savePreference,
  deliveryCategories,
  type Delivery,
  type Quiet,
  type Channels,
  type Alerts,
  type SettingsContext,
} from '~/lib/account-settings'
import { saveBlob } from '~/lib/document-download'
import { fromSelectValue, selectItem, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import AsyncState from '~/components/molecules/AsyncState.vue'
const { ctx } = defineProps<{ ctx: SettingsContext }>()
const labels = {
  chat: 'Chat',
  forum: 'Forum',
  job_updates: 'Aufträge',
  assignments: 'Einsätze',
  courses: 'Kurse',
  events: 'Termine',
  invoices: 'Rechnungen',
  company_orders: 'Firmenbestellungen',
  reminders: 'Erinnerungen',
  announcements: 'Ankündigungen',
  other: 'Sonstiges',
}
const pushCategories = deliveryCategories.filter((key) => key !== 'company_orders')
const baseTimeZones = ['Europe/Berlin', 'Europe/Vienna', 'Europe/Zurich', 'Europe/London', 'UTC']
function supportedTimeZones(): string[] {
  try {
    if (typeof Intl.supportedValuesOf === 'function') {
      const list = Intl.supportedValuesOf('timeZone')
      if (list.length) return list
    }
  } catch {
    /* Fall back to common zones when Intl enumeration is unavailable. */
  }
  return baseTimeZones
}
const allTimeZones = supportedTimeZones()
function zoneOptions(current: string) {
  return current && !allTimeZones.includes(current) ? [current, ...allTimeZones] : allTimeZones
}
const choices = {
  delivery_preferences: 'Zustellung',
  attention_preferences: 'Ruhezeiten',
  notification_preferences: 'Im Portal',
  notification_channel_preferences: 'E-Mail und Push',
}
type Key = keyof typeof choices
const keys = (Object.keys(choices) as Key[]).filter((key) => !ctx.academy || key === 'delivery_preferences')
const selected = ref<Key>()
const pendingTab = ref<Key>()
const delivery = ref<Delivery>(),
  quiet = ref<Quiet>(),
  alerts = ref<Alerts>(),
  channels = ref<Channels>()
const alertKeys = computed(() =>
  Object.keys(alerts.value ?? {}).filter((key): key is Exclude<keyof Alerts, 'version'> => key !== 'version'),
)
const start = ref(''),
  end = ref(''),
  savedSnapshot = ref(''),
  busy = ref(false),
  message = ref(''),
  messageTone = ref<'success' | 'info' | 'destructive'>('success'),
  failed = ref(false)
function currentSnapshot(): string {
  if (delivery.value) {
    return JSON.stringify({
      ...delivery.value,
      quiet_start: start.value || null,
      quiet_end: end.value || null,
    })
  }
  return JSON.stringify(quiet.value ?? alerts.value ?? channels.value ?? null)
}
const dirty = computed(() => Boolean(savedSnapshot.value && currentSnapshot() !== savedSnapshot.value))
function requestTab(key: Key) {
  if (busy.value || key === selected.value) return
  if (dirty.value) {
    pendingTab.value = key
    return
  }
  void load(key)
}
function confirmDiscardTab() {
  const next = pendingTab.value
  pendingTab.value = undefined
  if (next) void load(next)
}
async function load(key: Key) {
  if (busy.value || ctx.signal.aborted) return
  selected.value = key
  busy.value = true
  message.value = ''
  failed.value = false
  savedSnapshot.value = ''
  channels.value = undefined
  quiet.value = undefined
  alerts.value = undefined
  delivery.value = undefined
  try {
    if (key === 'notification_channel_preferences') {
      const next = await readPreference(ctx, key)
      if (!ctx.signal.aborted) channels.value = next
    } else if (key === 'attention_preferences') {
      const next = await readPreference(ctx, key)
      if (!ctx.signal.aborted) quiet.value = next
    } else if (key === 'notification_preferences') {
      const next = await readPreference(ctx, key)
      if (!ctx.signal.aborted) alerts.value = next
    } else {
      const next = await readPreference(ctx, key)
      if (!ctx.signal.aborted) {
        delivery.value = next
        start.value = next.quiet_start ?? ''
        end.value = next.quiet_end ?? ''
      }
    }
    if (!ctx.signal.aborted) savedSnapshot.value = currentSnapshot()
  } catch {
    if (!ctx.signal.aborted) failed.value = true
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
function applyBrowserTimeZone() {
  try {
    const zone = Intl.DateTimeFormat().resolvedOptions().timeZone
    if (!zone) return
    if (delivery.value) delivery.value = { ...delivery.value, time_zone: zone }
    else if (quiet.value) quiet.value = { ...quiet.value, time_zone: zone }
    messageTone.value = 'info'
    message.value = `Browser-Zeitzone (${zone}) übernommen. Zum Speichern bestätigen.`
  } catch {
    messageTone.value = 'destructive'
    message.value = 'Browser-Zeitzone konnte nicht ermittelt werden.'
  }
}
onMounted(() => {
  const first = keys[0]
  if (first) void load(first)
})
function setAllAlerts(enabled: boolean) {
  if (!alerts.value || !ctx.writable) return
  const next: Alerts = { ...alerts.value }
  for (const key of alertKeys.value) next[key] = enabled
  alerts.value = next
}
function setAllChannel(channel: 'email' | 'push', enabled: boolean) {
  if (!channels.value || !ctx.writable) return
  if (channel === 'email') {
    const email = { ...channels.value.channels.email }
    for (const key of deliveryCategories) email[key] = enabled
    channels.value = { ...channels.value, channels: { ...channels.value.channels, email } }
  } else {
    const push = { ...channels.value.channels.push }
    for (const key of pushCategories) push[key] = enabled
    channels.value = { ...channels.value, channels: { ...channels.value.channels, push } }
  }
}
function resetDefaults() {
  if (!ctx.writable) return
  message.value = ''
  if (delivery.value) {
    delivery.value = {
      ...delivery.value,
      email_enabled: true,
      time_zone: 'Europe/Berlin',
      quiet_start: null,
      quiet_end: null,
    }
    start.value = ''
    end.value = ''
  } else if (quiet.value) {
    quiet.value = {
      ...quiet.value,
      enabled: false,
      time_zone: 'Europe/Berlin',
      start_time: '22:00',
      end_time: '07:00',
    }
  } else if (alerts.value) {
    setAllAlerts(true)
  } else if (channels.value) {
    setAllChannel('email', true)
    setAllChannel('push', true)
  }
  messageTone.value = 'info'
  message.value = 'Standardwerte übernommen. Zum Speichern bestätigen.'
}
function zoneItems(current: string): PortalSelectItem[] {
  return zoneOptions(current).map((zone) => selectItem(zone, zone))
}
function onDeliveryZoneChange(raw: unknown) {
  const zone = fromSelectValue(raw)
  if (delivery.value && zone) delivery.value.time_zone = zone
}
function onQuietZoneChange(raw: unknown) {
  const zone = fromSelectValue(raw)
  if (quiet.value && zone) quiet.value.time_zone = zone
}
function setDeliveryEmail(checked: boolean) {
  if (delivery.value) delivery.value.email_enabled = checked
}
function setQuietEnabled(checked: boolean) {
  if (quiet.value) quiet.value.enabled = checked
}
function setAlert(key: Exclude<keyof Alerts, 'version'>, checked: boolean) {
  if (alerts.value) alerts.value[key] = checked
}
function setEmailChannel(key: (typeof deliveryCategories)[number], checked: boolean) {
  if (channels.value) channels.value.channels.email[key] = checked
}
function setPushChannel(key: (typeof pushCategories)[number], checked: boolean) {
  if (channels.value) channels.value.channels.push[key] = checked
}
function alertColor(tone: 'success' | 'info' | 'destructive'): 'success' | 'info' | 'error' {
  return tone === 'destructive' ? 'error' : tone
}
function exportJson() {
  if (!selected.value) return
  const payload = delivery.value
    ? { ...delivery.value, quiet_start: start.value || null, quiet_end: end.value || null }
    : (quiet.value ?? alerts.value ?? channels.value)
  if (!payload) return
  const blob = new Blob([JSON.stringify({ key: selected.value, preferences: payload }, null, 2)], {
    type: 'application/json;charset=utf-8',
  })
  saveBlob(blob, `${selected.value}.json`)
}
async function save() {
  if (busy.value || !ctx.writable || ctx.signal.aborted) return
  busy.value = true
  message.value = ''
  try {
    if (!navigator.onLine) throw new Error('offline')
    if (delivery.value) {
      const next = await savePreference(ctx, 'delivery_preferences', {
        ...delivery.value,
        quiet_start: start.value || null,
        quiet_end: end.value || null,
      })
      if (ctx.signal.aborted) return
      delivery.value = next
    } else if (quiet.value) {
      const next = await savePreference(ctx, 'attention_preferences', quiet.value)
      if (ctx.signal.aborted) return
      quiet.value = next
    } else if (alerts.value) {
      const next = await savePreference(ctx, 'notification_preferences', alerts.value)
      if (ctx.signal.aborted) return
      alerts.value = next
    } else if (channels.value) {
      const next = await savePreference(ctx, 'notification_channel_preferences', channels.value)
      if (ctx.signal.aborted) return
      channels.value = next
    } else return
    savedSnapshot.value = currentSnapshot()
    messageTone.value = 'success'
    message.value = 'Einstellungen gespeichert.'
  } catch {
    if (!ctx.signal.aborted) {
      messageTone.value = 'destructive'
      message.value = 'Nicht bestätigt. Prüfe deine Eingaben oder lade die Einstellungen neu.'
    }
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
</script>
<template>
  <UCard :class="portalCardClass({ accent: 'yellow' })" :ui="{ body: 'grid min-w-0 gap-4 p-5' }">
    <h2 class="font-display text-lg font-semibold tracking-tight">Benachrichtigungen</h2>
    <div class="flex flex-wrap gap-2">
      <UButton
        v-for="key in keys"
        :key="key"
        class="rounded-full"
        :disabled="busy"
        :color="selected === key ? 'primary' : 'neutral'"
        :variant="selected === key ? 'soft' : 'outline'"
        :aria-pressed="selected === key"
        @click="requestTab(key)"
        >{{ choices[key] }}</UButton
      >
    </div>
    <UAlert
      v-if="dirty"
      color="warning"
      variant="subtle"
      role="status"
      description="Du hast ungespeicherte Änderungen in diesem Bereich."
    />
    <template v-if="selected">
      <AsyncState
        v-if="failed || (!delivery && !alerts && !channels && !quiet)"
        :state="failed ? 'unavailable' : 'loading'"
        @retry="load(selected)"
      />
      <form v-else class="grid gap-3" @submit.prevent="save">
        <fieldset :disabled="busy || !ctx.writable" class="grid min-w-0 gap-3">
          <template v-if="delivery">
            <UCheckbox
              :model-value="delivery.email_enabled"
              label="Per E-Mail benachrichtigen"
              @update:model-value="setDeliveryEmail($event === true)"
            />
            <div class="grid gap-1.5 sm:grid-cols-[1fr_auto] sm:items-end">
              <label class="grid gap-1 text-sm font-medium"
                >Zeitzone<USelect
                  :model-value="delivery.time_zone"
                  :items="zoneItems(delivery.time_zone)"
                  value-key="value"
                  label-key="label"
                  required
                  @update:model-value="onDeliveryZoneChange"
              /></label>
              <UButton
                type="button"
                color="neutral"
                variant="outline"
                size="sm"
                class="rounded-full"
                @click="applyBrowserTimeZone"
              >
                Browser-Zeitzone übernehmen
              </UButton>
            </div>
            <div class="grid gap-3 sm:grid-cols-2">
              <label class="grid gap-1 text-sm font-medium"
                >Ruhezeit ab<UInput
                  :model-value="start"
                  type="time"
                  :required="!!end"
                  @update:model-value="start = String($event ?? '')"
              /></label>
              <label class="grid gap-1 text-sm font-medium"
                >Ruhezeit bis<UInput
                  :model-value="end"
                  type="time"
                  :required="!!start"
                  @update:model-value="end = String($event ?? '')"
              /></label>
            </div>
            <p class="text-sm text-muted-foreground">
              Für eine Zustellung ohne Ruhezeit beide Zeitfelder leeren.
            </p>
          </template>
          <template v-else-if="quiet">
            <UCheckbox
              :model-value="quiet.enabled"
              label="Tägliche Ruhezeit aktivieren"
              @update:model-value="setQuietEnabled($event === true)"
            />
            <div class="grid gap-1.5 sm:grid-cols-[1fr_auto] sm:items-end">
              <label class="grid gap-1 text-sm font-medium"
                >Zeitzone<USelect
                  :model-value="quiet.time_zone"
                  :items="zoneItems(quiet.time_zone)"
                  value-key="value"
                  label-key="label"
                  required
                  @update:model-value="onQuietZoneChange"
              /></label>
              <UButton
                type="button"
                color="neutral"
                variant="outline"
                size="sm"
                class="rounded-full"
                @click="applyBrowserTimeZone"
              >
                Browser-Zeitzone übernehmen
              </UButton>
            </div>
            <div class="grid gap-3 sm:grid-cols-2">
              <label class="grid gap-1 text-sm font-medium"
                >Beginn<UInput
                  :model-value="quiet.start_time"
                  type="time"
                  required
                  @update:model-value="quiet.start_time = String($event ?? '')"
              /></label>
              <label class="grid gap-1 text-sm font-medium"
                >Ende<UInput
                  :model-value="quiet.end_time"
                  type="time"
                  required
                  @update:model-value="quiet.end_time = String($event ?? '')"
              /></label>
            </div>
          </template>
          <div v-else-if="alerts" class="grid gap-3">
            <div class="flex flex-wrap gap-2">
              <UButton type="button" color="neutral" variant="outline" size="sm" @click="setAllAlerts(true)"
                >Alle aktivieren</UButton
              >
              <UButton type="button" color="neutral" variant="outline" size="sm" @click="setAllAlerts(false)"
                >Alle deaktivieren</UButton
              >
            </div>
            <div class="grid sm:grid-cols-2">
              <UCheckbox
                v-for="key in alertKeys"
                :key="key"
                :model-value="alerts[key]"
                :label="labels[key]"
                @update:model-value="setAlert(key, $event === true)"
              />
            </div>
          </div>
          <div v-else-if="channels" class="grid gap-4 sm:grid-cols-2">
            <div class="grid content-start gap-2">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <h3 class="font-semibold">E-Mail</h3>
                <div class="flex gap-1.5">
                  <UButton
                    type="button"
                    color="neutral"
                    variant="outline"
                    size="sm"
                    @click="setAllChannel('email', true)"
                    >Alle an</UButton
                  >
                  <UButton
                    type="button"
                    color="neutral"
                    variant="outline"
                    size="sm"
                    @click="setAllChannel('email', false)"
                    >Alle aus</UButton
                  >
                </div>
              </div>
              <UCheckbox
                v-for="key in deliveryCategories"
                :key="key"
                :model-value="channels.channels.email[key]"
                :label="labels[key]"
                @update:model-value="setEmailChannel(key, $event === true)"
              />
            </div>
            <div class="grid content-start gap-2">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <h3 class="font-semibold">Push</h3>
                <div class="flex gap-1.5">
                  <UButton
                    type="button"
                    color="neutral"
                    variant="outline"
                    size="sm"
                    @click="setAllChannel('push', true)"
                    >Alle an</UButton
                  >
                  <UButton
                    type="button"
                    color="neutral"
                    variant="outline"
                    size="sm"
                    @click="setAllChannel('push', false)"
                    >Alle aus</UButton
                  >
                </div>
              </div>
              <UCheckbox
                v-for="key in pushCategories"
                :key="key"
                :model-value="channels.channels.push[key]"
                :label="labels[key]"
                @update:model-value="setPushChannel(key, $event === true)"
              />
            </div>
          </div>
          <div class="flex flex-wrap gap-2">
            <UButton type="submit" color="primary" :disabled="busy || !ctx.writable"
              >Benachrichtigungen speichern</UButton
            >
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              icon="i-lucide-rotate-ccw"
              :disabled="busy || !ctx.writable"
              @click="resetDefaults"
            >
              Standardwerte
            </UButton>
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              icon="i-lucide-download"
              :disabled="busy"
              @click="exportJson"
            >
              Als JSON exportieren
            </UButton>
          </div>
        </fieldset>
        <UAlert
          v-if="message"
          :color="alertColor(messageTone)"
          variant="subtle"
          :role="messageTone === 'destructive' ? 'alert' : 'status'"
          :description="message"
        />
      </form>
    </template>
    <UModal
      :open="!!pendingTab"
      title="Ungespeicherte Änderungen verwerfen?"
      description="Wenn du den Bereich wechselst, gehen deine nicht gespeicherten Änderungen verloren."
      @update:open="!$event && (pendingTab = undefined)"
    >
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <UButton color="neutral" variant="outline" class="rounded-full" @click="pendingTab = undefined"
            >Weiter bearbeiten</UButton
          >
          <UButton color="error" variant="solid" class="rounded-full" @click="confirmDiscardTab"
            >Verwerfen &amp; wechseln</UButton
          >
        </div>
      </template>
    </UModal>
  </UCard>
</template>
