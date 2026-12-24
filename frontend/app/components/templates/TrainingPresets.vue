<script setup lang="ts">
import { computed, ref, toRef, watch } from 'vue'
import { useScopedRead } from '~/composables/useScopedRead'
import type { ScopedRpc } from '~/lib/scoped-rpc'
import { commandFailure } from '~/lib/review-command'
import {
  applyPreset,
  archivePreset,
  presetsFor,
  savePreset,
  type Offer,
  type TrainingPlan,
  type ReviewedOffer,
} from '~/lib/training-price'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
const props = defineProps<{ offer: Offer; request: ScopedRpc; review?: ReviewedOffer; disabled: boolean }>()
const plan = defineModel<TrainingPlan>({ required: true })
const emit = defineEmits<{ busy: [value: boolean] }>()
const open = ref(false)
const rpc = toRef(props, 'request')
const {
  value: presets,
  state,
  reload,
} = useScopedRead(rpc, () => (open.value ? props.offer.organisation_id : ''), presetsFor, 0, {
  cacheKey: 'training:presets',
})
const selected = ref('')
const name = ref('')
const current = computed(() => presets.value?.find((p) => p.id === selected.value))
const presetItems = computed(() => [
  selectItem('Neue Vorlage', ''),
  ...(presets.value ?? []).map((p) => selectItem(`${p.name} · ${p.currency}`, p.id)),
])
const matches = computed(() => current.value?.currency === props.offer.currency)
const saving = ref(false)
const valid = computed(() => !!name.value.trim() && !!props.review?.preview)
const warning = ref(''),
  notice = ref('')
const confirm = ref<'archive' | 'replace'>()
watch(
  [selected, name, () => props.review, () => props.request],
  () => {
    confirm.value = undefined
    notice.value = ''
    warning.value = ''
  },
  { flush: 'sync' },
)
watch(
  selected,
  () => {
    name.value = current.value?.name ?? ''
  },
  { flush: 'sync' },
)
function copy() {
  if (current.value && matches.value) plan.value = applyPreset(props.offer, plan.value, current.value)
}
async function mutate(action: 'archive' | 'replace' | 'new') {
  if (saving.value || props.disabled || !presets.value) return
  const existing = current.value
  if (action !== 'new' && (!existing || confirm.value !== action)) return
  if (action !== 'archive' && (!valid.value || !props.review)) return
  const request = rpc.value,
    offer = props.offer
  saving.value = true
  emit('busy', true)
  warning.value = notice.value = ''
  try {
    const result =
      action === 'archive'
        ? await archivePreset(request, offer.organisation_id, existing!)
        : await savePreset(
            request,
            offer,
            plan.value,
            props.review!,
            name.value,
            action === 'new' ? undefined : existing,
          )
    if (request !== rpc.value || offer !== props.offer || !presets.value) return
    const rest = presets.value.filter((p) => p.id !== result.id)
    presets.value = action === 'archive' ? rest : [...rest, result]
    selected.value = action === 'archive' ? '' : result.id
    notice.value = action === 'archive' ? 'Vorlage archiviert.' : 'Vorlage gespeichert.'
  } catch (err) {
    if (request !== rpc.value) return
    const failure = commandFailure(err)
    warning.value =
      failure.key === 'uncertain'
        ? 'Die Bestätigung fehlt. Lade die Vorlagen vor einem weiteren Versuch neu.'
        : failure.text
    if (failure.key === 'denied') {
      presets.value = undefined
      state.value = 'denied'
    }
  } finally {
    saving.value = false
    emit('busy', false)
    confirm.value = undefined
  }
}
function refresh() {
  selected.value = ''
  warning.value = ''
  reload()
}
</script>
<template>
  <PortalDisclosure v-model:open="open" label="Preisvorlagen des Unternehmens" :disabled="saving">
    <AsyncState v-if="!presets" :state="state" @retry="reload" />
    <div v-else class="grid min-w-0 gap-3 text-sm">
      <fieldset :disabled="disabled || saving || !!warning" class="grid min-w-0 gap-3">
        <FieldLabel label="Vorlage auswählen">
          <USelect
            :model-value="toSelectValue(selected)"
            :items="presetItems"
            value-key="value"
            label-key="label"
            class="w-full"
            @update:model-value="selected = fromSelectValue($event)"
          />
        </FieldLabel>
        <p v-if="current && !matches" class="text-muted-foreground">Diese Vorlage hat eine andere Währung.</p>
        <UButton v-if="matches" type="button" color="neutral" variant="outline" size="sm" @click="copy"
          >Positionen übernehmen</UButton
        >
        <FieldLabel
          label="Name der Preisvorlage"
          hint="Enthält die geprüften Positionen und den Basissatz. Pausen und einzelne Terminpreise bleiben beim Auftrag."
          ><UInput
            :model-value="name"
            maxlength="120"
            class="w-full"
            @update:model-value="name = String($event ?? '')"
        /></FieldLabel>
        <div v-if="!confirm" class="flex flex-wrap gap-2">
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            :disabled="!valid"
            @click="mutate('new')"
            >Als neue Vorlage speichern</UButton
          >
          <UButton
            v-if="matches"
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            :disabled="!valid"
            @click="confirm = 'replace'"
            >Vorlage ersetzen</UButton
          >
          <UButton
            v-if="current"
            type="button"
            color="neutral"
            variant="ghost"
            size="sm"
            @click="confirm = 'archive'"
            >Vorlage archivieren</UButton
          >
        </div>
        <div v-else-if="current" class="flex flex-wrap items-center gap-2">
          <span class="wrap-anywhere"
            >{{ current.name }} wirklich {{ confirm === 'archive' ? 'archivieren' : 'ersetzen' }}?</span
          >
          <UButton type="button" color="primary" variant="solid" size="sm" @click="mutate(confirm)"
            >Bestätigen</UButton
          >
          <UButton type="button" color="neutral" variant="outline" size="sm" @click="confirm = undefined"
            >Abbrechen</UButton
          >
        </div>
      </fieldset>
      <div v-if="warning" role="alert" class="text-danger">
        {{ warning }}
        <UButton type="button" color="primary" variant="link" size="sm" @click="refresh"
          >Vorlagen neu laden</UButton
        >
      </div>
      <p v-if="notice" role="status" class="text-success">{{ notice }}</p>
    </div>
  </PortalDisclosure>
</template>
