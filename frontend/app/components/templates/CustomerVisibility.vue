<script setup lang="ts">
import { onScopeDispose, ref, watch } from 'vue'
import { customerVisibility, type CustomerVisibility } from '~/lib/customer-visibility'
import { httpStatus, type RequestContext } from '~/lib/scoped-rpc'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
const props = defineProps<{ ctx: RequestContext; company?: string }>()
const saved = ref<CustomerVisibility>(),
  mode = ref<CustomerVisibility['mode']>('scheduled'),
  hours = ref(''),
  busy = ref(false),
  message = ref(''),
  messageTone = ref<'success' | 'destructive' | 'info'>('info'),
  failed = ref(false),
  stale = ref(false)
let activeController: AbortController | undefined
onScopeDispose(() => activeController?.abort())

async function request(write = false) {
  if (props.ctx.signal.aborted || (write && (busy.value || !saved.value || stale.value))) return
  activeController?.abort()
  const controller = new AbortController()
  activeController = controller
  const signal = AbortSignal.any([controller.signal, props.ctx.signal])
  const scopedCtx = { ...props.ctx, signal }
  busy.value = true
  message.value = ''
  failed.value = false
  try {
    if (!navigator.onLine) throw new Error('offline')
    const result = await customerVisibility(
      scopedCtx,
      props.company,
      write && saved.value
        ? { mode: mode.value, lead_hours: Number(hours.value), revision: saved.value.revision }
        : undefined,
    )
    if (signal.aborted) return
    stale.value = false
    saved.value = result
    mode.value = result.mode
    hours.value = String(result.lead_hours)
    if (write) {
      message.value = 'Freigabe gespeichert.'
      messageTone.value = 'success'
    }
  } catch (cause) {
    if (signal.aborted) return
    if (write) {
      const isConflict = httpStatus(cause) === 409
      stale.value = isConflict
      message.value = isConflict
        ? 'Änderung nicht bestätigt (Konflikt, HTTP 409). Bitte vor einer weiteren Änderung den aktuellen Stand laden.'
        : 'Änderung konnte nicht gespeichert werden. Bitte Verbindung und Eingaben prüfen und erneut versuchen.'
      messageTone.value = 'destructive'
    } else {
      failed.value = true
      saved.value = undefined
    }
  } finally {
    if (activeController === controller) busy.value = false
  }
}

watch(
  [() => props.company, () => props.ctx],
  () => {
    saved.value = undefined
    stale.value = false
    message.value = ''
    failed.value = false
    void request()
  },
  { immediate: true },
)
</script>
<template>
  <section class="grid min-w-0 gap-4">
    <PageHeader
      v-if="!company"
      :level="2"
      accent="lilac"
      title="Kundendaten bei Aufträgen"
      description="Steuert, ab wann Lehrkräfte Kundendaten zu zugewiesenen Aufträgen einsehen können."
    />
    <Card accent="lilac" class="grid min-w-0 gap-4 rounded-2xl p-5">
      <h2 v-if="company" class="font-display text-lg font-semibold tracking-tight">
        Kundendaten bei Aufträgen
      </h2>
      <p class="text-sm text-muted-foreground">
        {{
          company
            ? 'Diese Regel gilt für das ausgewählte Unternehmen.'
            : 'Diese Regel gilt für alle Unternehmen ohne eigene Einstellung.'
        }}
      </p>
      <AsyncState v-if="!saved" :state="failed ? 'unavailable' : 'loading'" @retry="request()" />
      <form v-else class="grid gap-3" @submit.prevent="request(true)">
        <label class="grid gap-1 text-sm font-medium"
          >Sichtbar für Lehrkräfte<Select v-model="mode" :disabled="busy || stale">
            <option v-if="company" value="inherit">Plattformstandard</option>
            <option value="scheduled">Vor dem ersten Termin</option>
            <option value="on_confirmation">Bei bestätigter Übernahme</option>
            <option value="management_only">Nur für die Verwaltung</option>
          </Select></label
        >
        <label v-if="mode === 'scheduled'" class="grid gap-1 text-sm font-medium"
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
        <Alert v-if="message" :tone="messageTone" role="status">{{ message }}</Alert>
      </form>
    </Card>
  </section>
</template>
