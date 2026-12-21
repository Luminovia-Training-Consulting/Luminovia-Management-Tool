<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { computed } from 'vue'
import { Trash2 } from 'lucide-vue-next'
import { kinds } from '~/lib/compensation'
import {
  basisNames,
  treatmentNames,
  componentKinds,
  componentBases,
  commissionTreatments,
  usesManualQuantity,
  usesAgreedRate,
  allowsSessionRates,
  physicalBases,
  type Offer,
  type TrainingComponent,
} from '~/lib/training-price'
import { shortInstant } from '~/lib/review-command'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import Select from '~/components/ui/Select.vue'
import Input from '~/components/ui/Input.vue'
import Button from '~/components/ui/Button.vue'
const props = defineProps<{
  value: TrainingComponent
  position: number
  physical: Offer['sessions']
  currency: string
}>()
const emit = defineEmits<{ change: [value: TrainingComponent]; remove: [] }>()
const bases = computed(() => (props.value.kind === 'on_site' ? physicalBases : componentBases))
function update(change: Partial<TrainingComponent>) {
  const next = { ...props.value, ...change }
  if (next.kind === 'on_site' && !physicalBases.some((k) => k === next.basis)) next.basis = 'physical_day'
  if (!allowsSessionRates(next)) delete next.session_rates
  if (!usesManualQuantity(next.basis)) delete next.quantity
  if (!usesAgreedRate(next.treatment)) delete next.agreed_rate
  emit('change', next)
}
function updateRate(id: string, rate: string | undefined) {
  update({ session_rates: { ...props.value.session_rates, [id]: rate ?? '' } })
}
</script>
<template>
  <fieldset class="grid min-w-0 gap-3 rounded-lg border p-3">
    <legend class="px-1 text-sm font-semibold">Position {{ position }}</legend>
    <div class="grid min-w-0 gap-3 sm:grid-cols-2">
      <FieldLabel label="Art">
        <Select
          :model-value="value.kind"
          @update:model-value="update({ kind: $event as TrainingComponent['kind'] })"
        >
          <option v-for="k in componentKinds" :key="k" :value="k">{{ kinds[k] }}</option>
        </Select>
      </FieldLabel>
      <FieldLabel label="Bezeichnung"
        ><Input
          :model-value="value.label"
          maxlength="160"
          :placeholder="kinds[value.kind]"
          @update:model-value="update({ label: $event })"
      /></FieldLabel>
      <FieldLabel label="Berechnung je">
        <Select
          :model-value="value.basis"
          @update:model-value="update({ basis: $event as TrainingComponent['basis'] })"
        >
          <option v-for="b in bases" :key="b" :value="b">{{ basisNames[b] }}</option>
        </Select>
      </FieldLabel>
      <FieldLabel :label="'Kundenpreis (' + currency + ')'"
        ><Input
          inputmode="decimal"
          :model-value="value.customer_rate"
          @update:model-value="update({ customer_rate: $event })"
      /></FieldLabel>
      <FieldLabel label="Aufteilung">
        <Select
          :model-value="value.treatment"
          @update:model-value="update({ treatment: $event as TrainingComponent['treatment'] })"
        >
          <option v-for="t in commissionTreatments" :key="t" :value="t">{{ treatmentNames[t] }}</option>
        </Select>
      </FieldLabel>
      <FieldLabel v-if="usesManualQuantity(value.basis)" label="Menge"
        ><Input
          inputmode="decimal"
          :model-value="value.quantity ?? ''"
          @update:model-value="update({ quantity: $event })"
      /></FieldLabel>
      <FieldLabel
        v-if="usesAgreedRate(value.treatment)"
        :label="value.treatment === 'custom' ? 'Honorar je Einheit' : 'Plattformanteil je Einheit'"
        ><Input
          inputmode="decimal"
          :model-value="value.agreed_rate ?? ''"
          @update:model-value="update({ agreed_rate: $event })"
      /></FieldLabel>
    </div>
    <Disclosure
      v-if="allowsSessionRates(value) && physical.length"
      class="text-sm"
      trigger-class="font-medium"
      label="Einzelne Präsenztermine abweichend bepreisen"
    >
      <div class="grid gap-3 sm:grid-cols-2">
        <FieldLabel v-for="date in physical" :key="date.id" :label="shortInstant(date.starts_at)"
          ><Input
            inputmode="decimal"
            :placeholder="value.customer_rate"
            :model-value="value.session_rates?.[date.id] ?? ''"
            @update:model-value="updateRate(date.id, $event)"
        /></FieldLabel>
      </div>
    </Disclosure>
    <FieldLabel
      label="Begründung"
      hint="Erforderlich bei eigenen Mengen, abweichenden Sätzen oder individueller Aufteilung."
    >
      <Input :model-value="value.reason" maxlength="500" @update:model-value="update({ reason: $event })" />
    </FieldLabel>
    <Button class="justify-self-start text-danger" variant="ghost" size="sm" @click="emit('remove')"
      ><Trash2 aria-hidden="true" />Position entfernen</Button
    >
  </fieldset>
</template>
