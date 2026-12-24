<script setup lang="ts">
import { computed, ref } from 'vue'
import { payDraft, payTerms, type Compensation, type PayDraft } from '~/lib/compensation'
import { financeCurrencies } from '~/lib/finance'
import type { PortalSelectItem } from '~/lib/select-items'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
const props = defineProps<{ value: Compensation; busy: boolean; locked: boolean }>()
const emit = defineEmits<{ save: [draft: PayDraft] }>()
const draft = ref(payDraft(props.value))
const modeItems: PortalSelectItem[] = [
  { label: 'Prozentualer Anteil', value: 'percent' },
  { label: 'Fester Tagessatz', value: 'daily' },
]
const currencyItems: PortalSelectItem[] = financeCurrencies.map((currency) => ({
  label: currency,
  value: currency,
}))
function setCurrency(value: unknown) {
  const match = financeCurrencies.find((currency) => currency === value)
  if (match) draft.value.currency = match
}
const terms = computed(() => payTerms(props.value, draft.value))
const changed = computed(
  () =>
    terms.value &&
    (terms.value.p_mode !== props.value.mode ||
      terms.value.p_daily_rate !== props.value.daily_rate ||
      terms.value.p_percent !== props.value.percent ||
      terms.value.p_currency !== props.value.currency ||
      !props.value.is_customized),
)
function submit() {
  if (changed.value && !props.busy && !props.locked) emit('save', { ...draft.value })
}
</script>
<template>
  <form class="grid min-w-0 gap-3" @submit.prevent="submit">
    <div class="flex flex-wrap items-center gap-2">
      <UBadge color="neutral" variant="soft">{{
        value.is_customized ? 'Individuelle Vereinbarung' : 'Rollenstandard'
      }}</UBadge>
      <span class="text-sm text-muted-foreground">Bereits bestätigte Aufträge bleiben unverändert.</span>
    </div>
    <fieldset class="grid min-w-0 gap-3 sm:grid-cols-2" :disabled="busy || locked">
      <FieldLabel label="Vergütungsmodell"
        ><USelect
          :model-value="draft.mode"
          :items="modeItems"
          value-key="value"
          label-key="label"
          class="w-full"
          @update:model-value="draft.mode = $event === 'daily' ? 'daily' : 'percent'"
      /></FieldLabel>
      <FieldLabel v-if="draft.mode === 'percent'" label="Anteil am Unternehmensbudget (%)"
        ><UInput v-model="draft.percent" class="w-full" inputmode="decimal" required :aria-invalid="!terms"
      /></FieldLabel>
      <template v-else>
        <FieldLabel label="Honorar je Unterrichtstag"
          ><UInput v-model="draft.daily" class="w-full" inputmode="decimal" required :aria-invalid="!terms"
        /></FieldLabel>
        <FieldLabel label="Währung"
          ><USelect
            :model-value="draft.currency"
            :items="currencyItems"
            value-key="value"
            label-key="label"
            class="w-full"
            @update:model-value="setCurrency"
        /></FieldLabel>
      </template>
    </fieldset>
    <p v-if="!terms" role="alert" class="text-sm text-danger">
      {{
        draft.mode === 'percent'
          ? 'Gib einen Anteil von 0 bis 100 ein.'
          : 'Gib einen nicht negativen Tagessatz ein.'
      }}
      Maximal zwei Nachkommastellen.
    </p>
    <UButton type="submit" class="justify-self-start" :disabled="busy || locked || !changed">{{
      busy ? 'Wird gespeichert …' : 'Dozentenhonorar speichern'
    }}</UButton>
  </form>
</template>
