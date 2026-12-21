<script setup lang="ts">
import { computed, ref } from 'vue'
import { payDraft, payTerms, type Compensation, type PayDraft } from '~/lib/compensation'
import { financeCurrencies } from '~/lib/finance'
import Button from '~/components/ui/Button.vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Badge from '~/components/ui/Badge.vue'
const props = defineProps<{ value: Compensation; busy: boolean; locked: boolean }>()
const emit = defineEmits<{ save: [draft: PayDraft] }>()
const draft = ref(payDraft(props.value))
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
      <Badge variant="secondary">{{
        value.is_customized ? 'Individuelle Vereinbarung' : 'Rollenstandard'
      }}</Badge>
      <span class="text-sm text-muted-foreground">Bereits bestätigte Aufträge bleiben unverändert.</span>
    </div>
    <fieldset class="grid min-w-0 gap-3 sm:grid-cols-2" :disabled="busy || locked">
      <FieldLabel label="Vergütungsmodell"
        ><Select v-model="draft.mode"
          ><option value="percent">Prozentualer Anteil</option>
          <option value="daily">Fester Tagessatz</option></Select
        ></FieldLabel
      >
      <FieldLabel v-if="draft.mode === 'percent'" label="Anteil am Unternehmensbudget (%)"
        ><Input v-model="draft.percent" inputmode="decimal" required :aria-invalid="!terms"
      /></FieldLabel>
      <template v-else>
        <FieldLabel label="Honorar je Unterrichtstag"
          ><Input v-model="draft.daily" inputmode="decimal" required :aria-invalid="!terms"
        /></FieldLabel>
        <FieldLabel label="Währung"
          ><Select v-model="draft.currency"
            ><option v-for="currency in financeCurrencies" :key="currency" :value="currency">
              {{ currency }}
            </option></Select
          ></FieldLabel
        >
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
    <Button type="submit" class="justify-self-start" :disabled="busy || locked || !changed">{{
      busy ? 'Wird gespeichert …' : 'Dozentenhonorar speichern'
    }}</Button>
  </form>
</template>
