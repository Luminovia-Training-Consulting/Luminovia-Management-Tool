<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { retention, type Policy, type SettingsContext } from '~/lib/account-settings'
import Alert from '~/components/ui/Alert.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
const { ctx } = defineProps<{ ctx: SettingsContext }>()
const current = ref<Policy | null>(null),
  hours = ref(''),
  confirmed = ref(false),
  busy = ref(false),
  message = ref(''),
  messageTone = ref<'success' | 'destructive'>('success')
async function request(change = false) {
  if (busy.value || ctx.signal.aborted || (change && (!confirmed.value || !current.value?.can_edit))) return
  busy.value = true
  message.value = ''
  try {
    const next = await retention(
      ctx,
      change && current.value ? { hours: Number(hours.value), policy: current.value } : undefined,
    )
    if (ctx.signal.aborted) return
    current.value = next
    hours.value = String(next?.default_hours)
    if (change) {
      messageTone.value = 'success'
      message.value = 'Globale Löschfrist gespeichert.'
    }
  } catch {
    if (ctx.signal.aborted) return
    messageTone.value = 'destructive'
    message.value = 'Löschfrist nicht bestätigt. Bitte neu laden.'
  } finally {
    if (!ctx.signal.aborted) {
      confirmed.value = false
      busy.value = false
    }
  }
}
onMounted(() => request())
</script>
<template>
  <Card v-if="current || message" accent="lilac" class="grid gap-4 rounded-2xl p-5">
    <h2 class="font-display text-lg font-semibold tracking-tight">Globale Löschfrist für Chats</h2>
    <template v-if="current">
      <p>
        Diese Vorgabe gilt für alle Chats ohne eigene Frist. Ältere Nachrichten können dauerhaft gelöscht
        werden.
      </p>
      <label class="grid gap-1 text-sm font-medium"
        >Standardfrist<Select
          v-model="hours"
          :disabled="busy || !current.can_edit"
          @update:model-value="confirmed = false"
        >
          <option value="0">Keine automatische Löschung</option>
          <option value="8">8 Stunden</option>
          <option value="168">7 Tage</option>
          <option value="336">14 Tage</option>
        </Select></label
      >
      <template v-if="current.can_edit && Number(hours) !== current.default_hours">
        <Checkbox v-model="confirmed" :disabled="busy"
          >Ich bestätige die Änderung für das gesamte Portal.</Checkbox
        >
        <Button
          variant="destructive"
          class="justify-self-start"
          :disabled="busy || !confirmed"
          @click="request(true)"
          >Globale Frist speichern</Button
        >
      </template>
    </template>
    <Alert v-if="message" :tone="messageTone">{{ message }}</Alert>
    <Button v-if="!current" variant="outline" class="justify-self-start" :disabled="busy" @click="request()"
      >Neu laden</Button
    >
  </Card>
</template>
