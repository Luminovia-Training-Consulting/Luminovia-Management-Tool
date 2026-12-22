<script setup lang="ts">
import { ref, computed } from 'vue'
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
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Card from '~/components/ui/Card.vue'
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
const choices = {
  delivery_preferences: 'Zustellung',
  attention_preferences: 'Ruhezeiten',
  notification_preferences: 'Im Portal',
  notification_channel_preferences: 'E-Mail und Push',
}
type Key = keyof typeof choices
const keys = (Object.keys(choices) as Key[]).filter((key) => !ctx.academy || key === 'delivery_preferences')
const selected = ref<Key>()
const delivery = ref<Delivery>(),
  quiet = ref<Quiet>(),
  alerts = ref<Alerts>(),
  channels = ref<Channels>()
const alertKeys = computed(() =>
  Object.keys(alerts.value ?? {}).filter((key): key is Exclude<keyof Alerts, 'version'> => key !== 'version'),
)
const start = ref(''),
  end = ref(''),
  busy = ref(false),
  message = ref(''),
  failed = ref(false)
async function load(key: Key) {
  if (busy.value) return
  selected.value = key
  busy.value = true
  message.value = ''
  failed.value = false
  channels.value = undefined
  quiet.value = undefined
  alerts.value = undefined
  delivery.value = undefined
  try {
    if (key === 'notification_channel_preferences') channels.value = await readPreference(ctx, key)
    else if (key === 'attention_preferences') quiet.value = await readPreference(ctx, key)
    else if (key === 'notification_preferences') alerts.value = await readPreference(ctx, key)
    else {
      delivery.value = await readPreference(ctx, key)
      start.value = delivery.value.quiet_start ?? ''
      end.value = delivery.value.quiet_end ?? ''
    }
  } catch {
    failed.value = true
  } finally {
    busy.value = false
  }
}
async function save() {
  if (busy.value || !ctx.writable) return
  busy.value = true
  message.value = ''
  try {
    if (!navigator.onLine) throw new Error('offline')
    if (delivery.value)
      delivery.value = await savePreference(ctx, 'delivery_preferences', {
        ...delivery.value,
        quiet_start: start.value || null,
        quiet_end: end.value || null,
      })
    else if (quiet.value) quiet.value = await savePreference(ctx, 'attention_preferences', quiet.value)
    else if (alerts.value) alerts.value = await savePreference(ctx, 'notification_preferences', alerts.value)
    else if (channels.value)
      channels.value = await savePreference(ctx, 'notification_channel_preferences', channels.value)
    else return
    message.value = 'Einstellungen gespeichert.'
  } catch {
    message.value = 'Nicht bestätigt. Prüfe deine Eingaben oder lade die Einstellungen neu.'
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <Card accent="yellow" class="grid min-w-0 gap-4 rounded-2xl p-5">
    <h2 class="font-display text-lg font-semibold tracking-tight">Benachrichtigungen</h2>
    <div class="flex flex-wrap gap-2">
      <Button
        v-for="key in keys"
        :key="key"
        shape="pill"
        :disabled="busy"
        :variant="selected === key ? 'tinted' : 'outline'"
        :aria-pressed="selected === key"
        @click="load(key)"
        >{{ choices[key] }}</Button
      >
    </div>
    <template v-if="selected">
      <AsyncState
        v-if="failed || (!delivery && !alerts && !channels && !quiet)"
        :state="failed ? 'unavailable' : 'loading'"
        @retry="load(selected)"
      />
      <form v-else class="grid gap-3" @submit.prevent="save">
        <fieldset :disabled="busy || !ctx.writable" class="grid min-w-0 gap-3">
          <template v-if="delivery">
            <Checkbox v-model="delivery.email_enabled">Per E-Mail benachrichtigen</Checkbox>
            <label class="grid gap-1"
              >Zeitzone<Input v-model="delivery.time_zone" required placeholder="Europe/Berlin"
            /></label>
            <div class="grid gap-3 sm:grid-cols-2">
              <label class="grid gap-1"
                >Ruhezeit ab<Input v-model="start" type="time" :required="!!end"
              /></label>
              <label class="grid gap-1"
                >Ruhezeit bis<Input v-model="end" type="time" :required="!!start"
              /></label>
            </div>
            <p class="text-sm text-muted-foreground">
              Für eine Zustellung ohne Ruhezeit beide Zeitfelder leeren.
            </p>
          </template>
          <template v-else-if="quiet">
            <Checkbox v-model="quiet.enabled">Tägliche Ruhezeit aktivieren</Checkbox>
            <label class="grid gap-1"
              >Zeitzone<Input v-model="quiet.time_zone" required placeholder="Europe/Berlin"
            /></label>
            <div class="grid gap-3 sm:grid-cols-2">
              <label class="grid gap-1"
                >Beginn<Input v-model="quiet.start_time" type="time" required
              /></label>
              <label class="grid gap-1">Ende<Input v-model="quiet.end_time" type="time" required /></label>
            </div>
          </template>
          <div v-else-if="alerts" class="grid sm:grid-cols-2">
            <Checkbox v-for="key in alertKeys" :key="key" v-model="alerts[key]">{{ labels[key] }}</Checkbox>
          </div>
          <div v-else-if="channels" class="grid gap-4 sm:grid-cols-2">
            <div class="grid content-start">
              <h3 class="font-semibold">E-Mail</h3>
              <Checkbox v-for="key in deliveryCategories" :key="key" v-model="channels.channels.email[key]">{{
                labels[key]
              }}</Checkbox>
            </div>
            <div class="grid content-start">
              <h3 class="font-semibold">Push</h3>
              <Checkbox v-for="key in pushCategories" :key="key" v-model="channels.channels.push[key]">{{
                labels[key]
              }}</Checkbox>
            </div>
          </div>
          <Button type="submit" class="justify-self-start" :disabled="busy || !ctx.writable"
            >Benachrichtigungen speichern</Button
          >
        </fieldset>
        <p v-if="message" role="status">{{ message }}</p>
      </form>
    </template>
  </Card>
</template>
