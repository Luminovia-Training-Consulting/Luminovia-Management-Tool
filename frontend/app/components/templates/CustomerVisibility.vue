<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { customerVisibility, type CustomerVisibility } from '~/lib/customer-visibility'
import type { RequestContext } from '~/lib/scoped-rpc'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import Input from '~/components/ui/Input.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const { ctx, company } = defineProps<{ ctx: RequestContext; company?: string }>()
const saved = ref<CustomerVisibility>(),
  mode = ref<CustomerVisibility['mode']>('scheduled'),
  hours = ref(''),
  busy = ref(false),
  message = ref(''),
  failed = ref(false),
  stale = ref(false)
async function request(write = false) {
  if (busy.value || ctx.signal.aborted || (write && (!saved.value || stale.value))) return
  busy.value = true
  message.value = ''
  failed.value = false
  try {
    if (!navigator.onLine) throw new Error('offline')
    const result = await customerVisibility(
      ctx,
      company,
      write && saved.value
        ? { mode: mode.value, lead_hours: Number(hours.value), revision: saved.value.revision }
        : undefined,
    )
    stale.value = false
    saved.value = result
    mode.value = result.mode
    hours.value = String(result.lead_hours)
    if (write) message.value = 'Freigabe gespeichert.'
  } catch {
    if (write) {
      stale.value = true
      message.value = 'Änderung nicht bestätigt. Bitte vor einer weiteren Änderung den aktuellen Stand laden.'
    } else {
      failed.value = true
      saved.value = undefined
    }
  } finally {
    busy.value = false
  }
}
onMounted(() => request())
</script>
<template>
  <Card accent="lilac" class="grid min-w-0 gap-4 rounded-2xl p-5">
    <h2 class="font-display text-lg font-semibold tracking-tight">Kundendaten bei Aufträgen</h2>
    <p>
      {{
        company
          ? 'Diese Regel gilt für das ausgewählte Unternehmen.'
          : 'Diese Regel gilt für alle Unternehmen ohne eigene Einstellung.'
      }}
    </p>
    <AsyncState v-if="!saved" :state="failed ? 'unavailable' : 'loading'" @retry="request()" />
    <form v-else class="grid gap-3" @submit.prevent="request(true)">
      <label class="grid gap-1"
        >Sichtbar für Lehrkräfte<Select v-model="mode" :disabled="busy || stale">
          <option v-if="company" value="inherit">Plattformstandard</option>
          <option value="scheduled">Vor dem ersten Termin</option>
          <option value="on_confirmation">Bei bestätigter Übernahme</option>
          <option value="management_only">Nur für die Verwaltung</option>
        </Select></label
      >
      <label v-if="mode === 'scheduled'" class="grid gap-1"
        >Stunden vor dem ersten Termin<Input
          v-model="hours"
          type="number"
          step="1"
          min="0"
          max="8760"
          required
          :disabled="busy || stale"
      /></label>
      <div class="flex flex-wrap gap-2">
        <Button
          type="submit"
          shape="pill"
          :disabled="busy || stale || (saved.mode === mode && saved.lead_hours === Number(hours))"
          >Freigabe speichern</Button
        >
        <Button variant="outline" shape="pill" :disabled="busy" @click="request()"
          >Aktuellen Stand laden</Button
        >
      </div>
      <p v-if="message" role="status">{{ message }}</p>
    </form>
  </Card>
</template>
