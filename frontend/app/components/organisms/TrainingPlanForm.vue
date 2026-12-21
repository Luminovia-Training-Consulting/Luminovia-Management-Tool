<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { computed } from 'vue'
import { Plus } from 'lucide-vue-next'
import { blankLine, type Offer, type TrainingComponent, type TrainingPlan } from '~/lib/training-price'
import { shortInstant } from '~/lib/review-command'
import PriceComponent from '~/components/molecules/PriceComponent.vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
const props = defineProps<{ offer: Offer; disabled: boolean }>()
const plan = defineModel<TrainingPlan>({ required: true })
const physical = computed(() => props.offer.sessions.filter((s) => s.physical))
function line(index: number, component?: TrainingComponent) {
  const rows = plan.value.configuration.components.slice()
  if (component) rows[index] = component
  else rows.splice(index, 1)
  plan.value = { ...plan.value, configuration: { ...plan.value.configuration, components: rows } }
}
function updatePause(id: string, minutes: string | undefined) {
  plan.value = { ...plan.value, unpaid_breaks: { ...plan.value.unpaid_breaks, [id]: Number(minutes) } }
}
function unit(minutes: string | undefined) {
  plan.value = {
    ...plan.value,
    configuration: { ...plan.value.configuration, unit_minutes: Number(minutes) },
  }
}
</script>
<template>
  <fieldset class="grid min-w-0 gap-3" :disabled="disabled">
    <legend class="sr-only">Preisbestandteile und Pausen</legend>
    <FieldLabel label="Minuten je Unterrichtseinheit"
      ><Input
        type="number"
        min="1"
        max="1440"
        step="1"
        :model-value="String(plan.configuration.unit_minutes || '')"
        @update:model-value="unit"
    /></FieldLabel>
    <Disclosure
      v-if="offer.sessions.length"
      class="text-sm"
      trigger-class="font-medium"
      label="Unbezahlte Pausen in Minuten"
    >
      <div class="grid gap-3 sm:grid-cols-2">
        <FieldLabel v-for="s in offer.sessions" :key="s.id" :label="shortInstant(s.starts_at)">
          <Input
            type="number"
            min="0"
            step="1"
            :model-value="String(plan.unpaid_breaks[s.id] ?? 0)"
            @update:model-value="updatePause(s.id, $event)"
          />
        </FieldLabel>
      </div>
    </Disclosure>
    <PriceComponent
      v-for="(row, i) in plan.configuration.components"
      :key="i"
      :position="i + 1"
      :value="row"
      :physical="physical"
      :currency="offer.currency"
      @change="line(i, $event)"
      @remove="line(i)"
    />
    <Button
      variant="outline"
      class="justify-self-start"
      :disabled="plan.configuration.components.length >= 24"
      @click="line(plan.configuration.components.length, blankLine())"
      ><Plus aria-hidden="true" />Position hinzufügen</Button
    >
  </fieldset>
</template>
