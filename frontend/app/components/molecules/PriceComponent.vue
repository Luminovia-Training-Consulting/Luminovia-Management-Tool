<script setup lang="ts">
import { computed } from 'vue'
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
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
const props = defineProps<{
  value: TrainingComponent
  position: number
  physical: Offer['sessions']
  currency: string
}>()
const emit = defineEmits<{ change: [value: TrainingComponent]; remove: [] }>()
const bases = computed(() => (props.value.kind === 'on_site' ? physicalBases : componentBases))
const kindItems = computed(() => componentKinds.map((k) => ({ label: kinds[k], value: k })))
const basisItems = computed(() => bases.value.map((b) => ({ label: basisNames[b], value: b })))
const treatmentItems = computed(() =>
  commissionTreatments.map((t) => ({ label: treatmentNames[t], value: t })),
)
function asText(value: string | number | null | undefined): string {
  return value == null ? '' : String(value)
}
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
        <USelect
          :items="kindItems"
          :model-value="value.kind"
          class="w-full"
          @update:model-value="update({ kind: $event as TrainingComponent['kind'] })"
        />
      </FieldLabel>
      <FieldLabel label="Bezeichnung"
        ><UInput
          :model-value="value.label"
          maxlength="160"
          :placeholder="kinds[value.kind]"
          class="w-full"
          @update:model-value="update({ label: asText($event) })"
      /></FieldLabel>
      <FieldLabel label="Berechnung je">
        <USelect
          :items="basisItems"
          :model-value="value.basis"
          class="w-full"
          @update:model-value="update({ basis: $event as TrainingComponent['basis'] })"
        />
      </FieldLabel>
      <FieldLabel :label="'Kundenpreis (' + currency + ')'"
        ><UInput
          inputmode="decimal"
          :model-value="value.customer_rate"
          class="w-full"
          @update:model-value="update({ customer_rate: asText($event) })"
      /></FieldLabel>
      <FieldLabel label="Aufteilung">
        <USelect
          :items="treatmentItems"
          :model-value="value.treatment"
          class="w-full"
          @update:model-value="update({ treatment: $event as TrainingComponent['treatment'] })"
        />
      </FieldLabel>
      <FieldLabel v-if="usesManualQuantity(value.basis)" label="Menge"
        ><UInput
          inputmode="decimal"
          :model-value="value.quantity ?? ''"
          class="w-full"
          @update:model-value="update({ quantity: asText($event) })"
      /></FieldLabel>
      <FieldLabel
        v-if="usesAgreedRate(value.treatment)"
        :label="value.treatment === 'custom' ? 'Honorar je Einheit' : 'Plattformanteil je Einheit'"
        ><UInput
          inputmode="decimal"
          :model-value="value.agreed_rate ?? ''"
          class="w-full"
          @update:model-value="update({ agreed_rate: asText($event) })"
      /></FieldLabel>
    </div>
    <PortalDisclosure
      v-if="allowsSessionRates(value) && physical.length"
      class="text-sm"
      trigger-class="font-medium"
      label="Einzelne Präsenztermine abweichend bepreisen"
    >
      <div class="grid gap-3 sm:grid-cols-2">
        <FieldLabel v-for="date in physical" :key="date.id" :label="shortInstant(date.starts_at)"
          ><UInput
            inputmode="decimal"
            :placeholder="value.customer_rate"
            :model-value="value.session_rates?.[date.id] ?? ''"
            class="w-full"
            @update:model-value="updateRate(date.id, asText($event))"
        /></FieldLabel>
      </div>
    </PortalDisclosure>
    <FieldLabel
      label="Begründung"
      hint="Erforderlich bei eigenen Mengen, abweichenden Sätzen oder individueller Aufteilung."
    >
      <UInput
        :model-value="value.reason"
        maxlength="500"
        class="w-full"
        @update:model-value="update({ reason: asText($event) })"
      />
    </FieldLabel>
    <UButton
      class="justify-self-start"
      color="error"
      variant="ghost"
      size="sm"
      icon="i-lucide-trash-2"
      @click="emit('remove')"
      >Position entfernen</UButton
    >
  </fieldset>
</template>
