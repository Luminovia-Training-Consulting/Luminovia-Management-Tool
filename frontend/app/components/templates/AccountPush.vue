<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { readDevices, revoke, subscribe, pushCapability, type Device } from '~/lib/account-push'
import type { SettingsContext } from '~/lib/account-settings'
import { formatDateTimeDe } from '~/lib/format-cache'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
const { ctx } = defineProps<{ ctx: SettingsContext }>()
const state = ref<Awaited<ReturnType<typeof readDevices>>>()
const capability = ref(pushCapability())
const label = ref(''),
  busy = ref(false),
  message = ref(''),
  confirm = ref('')
async function request(action: 'load' | 'subscribe' | Device) {
  if (busy.value || ctx.signal.aborted || !ctx.writable) return
  busy.value = true
  message.value = ''
  try {
    if (!navigator.onLine) throw new Error('offline')
    const snapshot = state.value
    if (action !== 'load' && snapshot) {
      if (action === 'subscribe') await subscribe(ctx, snapshot.data, snapshot.current, label.value)
      else {
        if (confirm.value !== action.id) return
        await revoke(ctx, action, snapshot.current)
      }
      label.value = ''
      confirm.value = ''
      message.value = 'Geräteeinstellung bestätigt.'
    }
  } catch (error) {
    if (!ctx.signal.aborted) {
      message.value =
        error instanceof Error && error.message === 'cleanup'
          ? 'Gerät entfernt. Bitte lösche die lokale Berechtigung in den Browsereinstellungen.'
          : 'Einstellung nicht bestätigt. Bitte prüfe die Browserberechtigung und Verbindung.'
    }
  } finally {
    try {
      const next = await readDevices(ctx)
      if (!ctx.signal.aborted) state.value = next
    } catch {
      if (!ctx.signal.aborted) {
        state.value = undefined
        message.value = 'Geräte konnten nicht geladen werden.'
      }
    }
    if (!ctx.signal.aborted) {
      capability.value = pushCapability()
      busy.value = false
    }
  }
}
onMounted(() => {
  if (ctx.writable) void request('load')
})
</script>
<template>
  <Card accent="pink" class="grid min-w-0 gap-4 rounded-2xl p-5">
    <h2 class="font-display text-lg font-semibold tracking-tight">Push-Geräte</h2>
    <p class="text-sm text-muted-foreground">
      Benachrichtigungen zeigen einen allgemeinen Hinweis. Du öffnest die Details nach der Anmeldung im
      Portal.
    </p>
    <p v-if="!ctx.writable" class="text-sm text-muted-foreground">
      Push-Geräte können im schreibgeschützten Modus nicht bearbeitet werden.
    </p>
    <Button
      v-else-if="!state"
      class="justify-self-start"
      variant="outline"
      :disabled="busy || !ctx.writable"
      @click="request('load')"
      >Geräte anzeigen</Button
    >
    <template v-else>
      <p v-if="!state.data.enabled || !state.data.public_key">
        Push ist auf dieser Installation nicht aktiviert.
      </p>
      <p v-else-if="capability === 'install'">
        Füge das Portal zum Home-Bildschirm hinzu und öffne die installierte App.
      </p>
      <p v-else-if="capability === 'blocked'">
        Erlaube Benachrichtigungen in den Website-Einstellungen dieses Browsers.
      </p>
      <p v-else-if="capability !== 'ready'">Dieser Browser unterstützt keine Push-Benachrichtigungen.</p>
      <form v-else class="grid gap-2" @submit.prevent="request('subscribe')">
        <label class="grid gap-1 text-sm font-medium"
          >Gerätename (optional)<Input
            v-model="label"
            maxlength="80"
            :disabled="busy || !ctx.writable"
            :placeholder="state.current?.label || 'Dieses Gerät'"
        /></label>
        <Button type="submit" class="justify-self-start" :disabled="busy || !ctx.writable">{{
          state.current ? 'Zustimmung erneuern' : 'Push auf diesem Gerät aktivieren'
        }}</Button>
      </form>
      <p v-if="!state.data.devices.length" class="text-sm text-muted-foreground">
        Noch keine Geräte für Push-Benachrichtigungen registriert.
      </p>
      <ul v-else class="divide-y">
        <li
          v-for="device in state.data.devices"
          :key="device.id"
          class="flex flex-wrap items-center justify-between gap-2 py-2"
        >
          <div class="min-w-0 wrap-anywhere">
            <p>{{ device.label }}{{ device.id === state.current?.id ? ' (aktuell)' : '' }}</p>
            <p class="text-sm text-muted-foreground tabular-nums">
              Gültig bis {{ formatDateTimeDe(device.expires_at) }}
            </p>
          </div>
          <div class="flex flex-wrap gap-2">
            <Button
              v-if="confirm !== device.id"
              :disabled="busy || !ctx.writable"
              variant="outline"
              @click="confirm = device.id"
              >Gerät entfernen</Button
            >
            <template v-else>
              <Button :disabled="busy || !ctx.writable" variant="destructive" @click="request(device)"
                >Entfernung bestätigen</Button
              >
              <Button :disabled="busy" variant="ghost" @click="confirm = ''">Abbrechen</Button>
            </template>
          </div>
        </li>
      </ul>
    </template>
    <p v-if="message" role="status">{{ message }}</p>
  </Card>
</template>
