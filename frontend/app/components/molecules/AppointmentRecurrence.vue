<script setup lang="ts">
import type { SeriesDraft } from '~/lib/agenda-series'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
const rule = defineModel<SeriesDraft>({ required: true })
const frequencies = ['', 'daily', 'weekly', 'monthly', 'yearly'] as const
const frequencyItems = [
  selectItem('Einmalig', ''),
  selectItem('Täglich', 'daily'),
  selectItem('Wöchentlich', 'weekly'),
  selectItem('Monatlich', 'monthly'),
  selectItem('Jährlich', 'yearly'),
]
const monthlyPatternItems = [
  { label: 'Gleicher Monatstag', value: 'day-of-month' },
  { label: 'Gleicher Wochentag im Monat', value: 'weekday' },
]
const endItems = [
  { label: 'Anzahl', value: 'count' },
  { label: 'Enddatum', value: 'until' },
]
function setFrequency(value: unknown) {
  const next = fromSelectValue(value)
  const match = frequencies.find((item) => item === next)
  if (match !== undefined) rule.value.frequency = match
}
function setMonthlyPattern(value: unknown) {
  if (value === 'day-of-month' || value === 'weekday') rule.value.monthlyPattern = value
}
function toggle(day: number) {
  const days = rule.value.weekdays
  rule.value.weekdays = days.includes(day) ? days.filter((n) => n !== day) : [...days, day]
}
</script>
<template>
  <UFormField label="Wiederholung">
    <USelect
      :model-value="toSelectValue(rule.frequency)"
      :items="frequencyItems"
      value-key="value"
      label-key="label"
      class="w-full"
      @update:model-value="setFrequency"
    />
  </UFormField>
  <template v-if="rule.frequency">
    <UFormField label="Intervall" required>
      <UInput
        type="number"
        :model-value="rule.interval"
        min="1"
        max="52"
        required
        class="w-full"
        @update:model-value="rule.interval = String($event ?? '')"
      />
    </UFormField>
    <div v-if="rule.frequency === 'weekly'" class="grid gap-2">
      <p>Folgetermine an diesen Wochentagen</p>
      <div class="flex flex-wrap gap-1">
        <UButton
          v-for="(label, i) in ['Mo', 'Di', 'Mi', 'Do', 'Fr', 'Sa', 'So']"
          :key="label"
          type="button"
          size="sm"
          :color="rule.weekdays.includes(i + 1) ? 'primary' : 'neutral'"
          :variant="rule.weekdays.includes(i + 1) ? 'solid' : 'outline'"
          :aria-pressed="rule.weekdays.includes(i + 1)"
          @click="toggle(i + 1)"
          >{{ label }}</UButton
        >
      </div>
    </div>
    <UFormField v-if="rule.frequency === 'monthly'" label="Monatsregel">
      <USelect
        :model-value="rule.monthlyPattern"
        :items="monthlyPatternItems"
        value-key="value"
        label-key="label"
        class="w-full"
        @update:model-value="setMonthlyPattern"
      />
    </UFormField>
    <UFormField label="Serienende">
      <USelect v-model="rule.end" :items="endItems" value-key="value" label-key="label" class="w-full" />
    </UFormField>
    <UFormField v-if="rule.end === 'until'" label="Bis einschließlich" required>
      <UInput v-model="rule.until" type="date" required class="w-full" />
    </UFormField>
    <UFormField v-else label="Anzahl Termine" required>
      <UInput
        :model-value="rule.count"
        type="number"
        min="2"
        max="52"
        required
        class="w-full"
        @update:model-value="rule.count = String($event ?? '')"
      />
    </UFormField>
  </template>
</template>
