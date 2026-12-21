<script setup lang="ts">
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Button from '~/components/ui/Button.vue'
import type { SeriesDraft } from '~/lib/agenda-series'
const rule = defineModel<SeriesDraft>({ required: true })
function toggle(day: number) {
  const days = rule.value.weekdays
  rule.value.weekdays = days.includes(day) ? days.filter((n) => n !== day) : [...days, day]
}
</script>
<template>
  <label class="grid gap-1"
    >Wiederholung<Select v-model="rule.frequency"
      ><option value="">Einmalig</option>
      <option value="daily">Täglich</option>
      <option value="weekly">Wöchentlich</option>
      <option value="monthly">Monatlich</option>
      <option value="yearly">Jährlich</option></Select
    ></label
  >
  <template v-if="rule.frequency">
    <label class="grid gap-1"
      >Intervall<Input type="number" v-model="rule.interval" min="1" max="52" required
    /></label>
    <div v-if="rule.frequency === 'weekly'" class="grid gap-2">
      <p>Folgetermine an diesen Wochentagen</p>
      <div class="flex flex-wrap gap-1">
        <Button
          v-for="(label, i) in ['Mo', 'Di', 'Mi', 'Do', 'Fr', 'Sa', 'So']"
          :key="label"
          size="sm"
          :variant="rule.weekdays.includes(i + 1) ? 'default' : 'outline'"
          :aria-pressed="rule.weekdays.includes(i + 1)"
          @click="toggle(i + 1)"
          >{{ label }}</Button
        >
      </div>
    </div>
    <label v-if="rule.frequency === 'monthly'" class="grid gap-1"
      >Monatsregel<Select v-model="rule.monthlyPattern"
        ><option value="day-of-month">Gleicher Monatstag</option>
        <option value="weekday">Gleicher Wochentag im Monat</option></Select
      ></label
    >
    <label class="grid gap-1"
      >Serienende<Select v-model="rule.end"
        ><option value="count">Anzahl</option>
        <option value="until">Enddatum</option></Select
      ></label
    >
    <label v-if="rule.end === 'until'" class="grid gap-1"
      >Bis einschließlich<Input v-model="rule.until" type="date" required
    /></label>
    <label v-else class="grid gap-1"
      >Anzahl Termine<Input v-model="rule.count" type="number" min="2" max="52" required
    /></label>
  </template>
</template>
