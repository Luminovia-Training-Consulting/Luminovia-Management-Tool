<script setup lang="ts">
import { ref, onMounted } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { retention, type Policy, type SettingsContext } from '~/lib/account-settings'
import { fromSelectValue, selectItem, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
const { ctx } = defineProps<{ ctx: SettingsContext }>()
const retentionItems: PortalSelectItem[] = [
  selectItem('Keine automatische Löschung', '0'),
  selectItem('8 Stunden', '8'),
  selectItem('7 Tage', '168'),
  selectItem('14 Tage', '336'),
]
function onHoursChange(raw: unknown) {
  hours.value = fromSelectValue(raw)
  confirmed.value = false
}
const current = ref<Policy | null>(null),
  hours = ref(''),
  confirmed = ref(false),
  busy = ref(false),
  loaded = ref(false),
  unavailable = ref(false),
  message = ref(''),
  messageTone = ref<'success' | 'destructive'>('success')
async function request(change = false) {
  if (busy.value || ctx.signal.aborted || (change && (!confirmed.value || !current.value?.can_edit))) return
  busy.value = true
  message.value = ''
  unavailable.value = false
  try {
    const next = await retention(
      ctx,
      change && current.value ? { hours: Number(hours.value), policy: current.value } : undefined,
    )
    if (ctx.signal.aborted) return
    current.value = next
    if (next === null) {
      unavailable.value = true
      hours.value = ''
    } else {
      hours.value = String(next.default_hours)
    }
    if (change && next) {
      messageTone.value = 'success'
      message.value = 'Globale Löschfrist gespeichert.'
    }
  } catch {
    if (ctx.signal.aborted) return
    messageTone.value = 'destructive'
    message.value = 'Löschfrist nicht bestätigt. Bitte neu laden.'
  } finally {
    if (!ctx.signal.aborted) {
      loaded.value = true
      confirmed.value = false
      busy.value = false
    }
  }
}
onMounted(() => request())
</script>
<template>
  <UCard :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'grid gap-4 p-5' }">
    <h2 class="font-display text-lg font-semibold tracking-tight">Globale Löschfrist für Chats</h2>
    <AsyncState v-if="!loaded || (busy && !current)" state="loading" />
    <AsyncState
      v-else-if="unavailable && !current"
      state="unavailable"
      message="Globale Löschfrist ist für dieses Konto derzeit nicht verfügbar."
      @retry="request()"
    />
    <template v-else-if="current">
      <p>
        Diese Vorgabe gilt für alle Chats ohne eigene Frist. Ältere Nachrichten können dauerhaft gelöscht
        werden.
      </p>
      <label class="grid gap-1 text-sm font-medium"
        >Standardfrist<USelect
          :model-value="hours"
          :items="retentionItems"
          value-key="value"
          label-key="label"
          :disabled="busy || !current.can_edit"
          @update:model-value="onHoursChange"
      /></label>
      <template v-if="current.can_edit && Number(hours) !== current.default_hours">
        <UCheckbox
          :model-value="confirmed"
          :disabled="busy"
          label="Ich bestätige die Änderung für das gesamte Portal."
          @update:model-value="confirmed = $event === true"
        />
        <UButton
          color="error"
          variant="solid"
          class="justify-self-start"
          :disabled="busy || !confirmed"
          @click="request(true)"
          >Globale Frist speichern</UButton
        >
      </template>
    </template>
    <UAlert
      v-if="message"
      :color="messageTone === 'destructive' ? 'error' : 'success'"
      variant="subtle"
      :role="messageTone === 'destructive' ? 'alert' : 'status'"
      :description="message"
    />
    <UButton
      v-if="loaded && !current && !unavailable"
      color="neutral"
      variant="outline"
      class="justify-self-start"
      :disabled="busy"
      @click="request()"
      >Neu laden</UButton
    >
  </UCard>
</template>
