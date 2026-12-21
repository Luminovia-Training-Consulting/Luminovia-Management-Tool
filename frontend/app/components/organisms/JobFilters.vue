<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { computed } from 'vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Button from '~/components/ui/Button.vue'
import { jobStatus, type JobFilters } from '~/lib/jobs'
import { financeCurrencies } from '~/lib/finance'
defineProps<{ invalid: boolean }>()
defineEmits<{ reset: [] }>()
const filters = defineModel<JobFilters>({ required: true })
function field<K extends keyof JobFilters>(key: K) {
  return computed({
    get: () => filters.value[key],
    set: (value: JobFilters[K]) => {
      filters.value = { ...filters.value, [key]: value }
    },
  })
}
const customer = field('customer'),
  from = field('from'),
  to = field('to'),
  delivery = field('delivery'),
  status = field('status'),
  currency = field('currency'),
  unit = field('unit'),
  zone = field('zone'),
  sort = field('sort'),
  available = field('available_only')
const bounds = {
  min_total: 'Gesamt ab',
  max_total: 'Gesamt bis',
  min_rate: 'Satz ab',
  max_rate: 'Satz bis',
  min_hours: 'Stunden ab',
  max_hours: 'Stunden bis',
}
function amount(key: keyof typeof bounds, raw: unknown) {
  filters.value = { ...filters.value, [key]: String(raw ?? '').trim() === '' ? null : Number(raw) }
}
</script>
<template>
  <Disclosure class="w-full text-sm" trigger-class="font-medium" label="Filter und Sortierung">
    <div class="mt-4 grid min-w-0 gap-3 sm:grid-cols-2 lg:grid-cols-3">
      <label class="grid min-w-0 gap-1"
        >Auftraggeber<Input v-model="customer" maxlength="120" type="search" placeholder="Name"
      /></label>
      <label class="grid min-w-0 gap-1"
        >Von<Input type="date" v-model="from" :aria-invalid="invalid"
      /></label>
      <label class="grid min-w-0 gap-1">Bis<Input type="date" v-model="to" :aria-invalid="invalid" /></label>
      <label class="grid min-w-0 gap-1"
        >Durchführung<Select v-model="delivery">
          <option value="">Alle Formate</option>
          <option value="online">Online</option>
          <option value="onsite">Vor Ort</option>
          <option value="hybrid">Hybrid</option>
          <option value="mixed">Gemischt</option>
        </Select></label
      >
      <label class="grid min-w-0 gap-1"
        >Status<Select v-model="status"
          ><option value="">Alle Status</option>
          <option v-for="(label, key) in jobStatus" :key="key" :value="key">{{ label }}</option></Select
        ></label
      >
      <label class="grid min-w-0 gap-1"
        >Währung<Select v-model="currency"
          ><option value="">Alle Währungen</option>
          <option v-for="code in financeCurrencies" :key="code" :value="code">{{ code }}</option></Select
        ></label
      >
      <label class="grid min-w-0 gap-1"
        >Abrechnungseinheit<Select v-model="unit"
          ><option value="">Alle Einheiten</option>
          <option value="per_day">Tag</option>
          <option value="per_hour">Stunde</option>
          <option value="per_teaching_unit">Unterrichtseinheit</option>
          <option value="fixed_total">Pauschal</option></Select
        ></label
      >
      <label v-for="(label, key) in bounds" :key="key" class="grid min-w-0 gap-1"
        >{{ label
        }}<Input
          type="number"
          step="any"
          min="0"
          max="1000000000"
          :model-value="filters[key] === null ? '' : String(filters[key])"
          @update:model-value="amount(key, $event)"
      /></label>
      <label class="grid min-w-0 gap-1">Zeitzone<Input v-model="zone" required /></label>
      <label class="grid min-w-0 gap-1"
        >Sortierung<Select v-model="sort">
          <option value="soonest">Nächster Termin</option>
          <option value="newest">Neueste zuerst</option>
          <option value="oldest">Älteste zuerst</option>
          <option value="duration_asc">Kürzeste zuerst</option>
          <option value="title">Titel</option>
          <option value="total_asc">Gesamtbetrag aufsteigend</option>
          <option value="total_desc">Gesamtbetrag absteigend</option>
          <option value="rate_asc">Satz aufsteigend</option>
          <option value="rate_desc">Satz absteigend</option>
          <option value="topic_de_asc">Thema (DE)</option>
          <option value="topic_en_asc">Thema (EN)</option>
          <option value="customer_asc">Auftraggeber</option>
        </Select></label
      >
    </div>
    <p v-if="invalid" role="alert" class="mt-2 text-danger">
      Datumsbereich, Zeitzone und Grenzen prüfen. Beträge erfordern eine Währung, Sätze auch die
      Abrechnungseinheit.
    </p>
    <div class="mt-3 flex flex-wrap gap-2">
      <Button
        :variant="available ? 'secondary' : 'outline'"
        :aria-pressed="available"
        @click="available = !available"
        >Nur verfügbare Aufträge</Button
      >
      <Button variant="ghost" @click="$emit('reset')">Zurücksetzen</Button>
      <Button type="submit" :disabled="invalid">Filter anwenden</Button>
    </div>
  </Disclosure>
</template>
