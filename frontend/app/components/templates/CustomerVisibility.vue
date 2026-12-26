<script setup lang="ts">
import { computed, onScopeDispose, ref, watch } from 'vue'
import { customerVisibility, type CustomerVisibility } from '~/lib/customer-visibility'
import { httpStatus, type RequestContext } from '~/lib/scoped-rpc'
import { selectItem, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { abortSignalAny } from '~/lib/abort-signal'
const props = defineProps<{ ctx: RequestContext; company?: string }>()
const saved = ref<CustomerVisibility>(),
  mode = ref<CustomerVisibility['mode']>('scheduled'),
  hours = ref(''),
  busy = ref(false),
  message = ref(''),
  messageTone = ref<'success' | 'error' | 'info'>('info'),
  failed = ref(false),
  stale = ref(false)
const modeItems = computed<PortalSelectItem[]>(() => [
  ...(props.company ? [selectItem('Plattformstandard', 'inherit')] : []),
  selectItem('Vor dem ersten Termin', 'scheduled'),
  selectItem('Bei bestätigter Übernahme', 'on_confirmation'),
  selectItem('Nur für die Verwaltung', 'management_only'),
])
function setMode(value: unknown) {
  if (
    value === 'inherit' ||
    value === 'scheduled' ||
    value === 'on_confirmation' ||
    value === 'management_only'
  ) {
    mode.value = value
  }
}
let activeController: AbortController | undefined
onScopeDispose(() => activeController?.abort())

async function request(write = false) {
  if (props.ctx.signal.aborted || (write && (busy.value || !saved.value || stale.value))) return
  activeController?.abort()
  const controller = new AbortController()
  activeController = controller
  const signal = abortSignalAny([controller.signal, props.ctx.signal])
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
      messageTone.value = 'error'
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
    <UCard
      :class="[portalCardClass({ accent: 'lilac' }), 'min-w-0 rounded-2xl']"
      :ui="{ body: 'grid min-w-0 gap-4 p-5' }"
    >
      <h2 v-if="company" class="font-display text-lg font-semibold tracking-tight">
        Kundendaten bei Aufträgen
      </h2>
      <p class="text-sm text-muted">
        {{
          company
            ? 'Diese Regel gilt für das ausgewählte Unternehmen.'
            : 'Diese Regel gilt für alle Unternehmen ohne eigene Einstellung.'
        }}
      </p>
      <AsyncState v-if="!saved" :state="failed ? 'unavailable' : 'loading'" @retry="request()" />
      <form v-else class="grid gap-3" @submit.prevent="request(true)">
        <label class="grid gap-1 text-sm font-medium"
          >Sichtbar für Lehrkräfte<USelect
            :model-value="mode"
            :items="modeItems"
            value-key="value"
            label-key="label"
            :disabled="busy || stale"
            class="w-full"
            @update:model-value="setMode"
        /></label>
        <label v-if="mode === 'scheduled'" class="grid gap-1 text-sm font-medium"
          >Stunden vor dem ersten Termin<UInput
            :model-value="hours"
            type="number"
            step="1"
            min="0"
            max="8760"
            required
            :disabled="busy || stale"
            class="w-full"
            @update:model-value="hours = String($event ?? '')"
        /></label>
        <div class="flex flex-wrap gap-2">
          <UButton
            type="submit"
            color="primary"
            variant="solid"
            class="rounded-full"
            :disabled="busy || stale || (saved.mode === mode && saved.lead_hours === Number(hours))"
            >Freigabe speichern</UButton
          >
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="request()"
            >Aktuellen Stand laden</UButton
          >
        </div>
        <UAlert v-if="message" :color="messageTone" variant="soft" role="status" :description="message" />
      </form>
    </UCard>
  </section>
</template>
