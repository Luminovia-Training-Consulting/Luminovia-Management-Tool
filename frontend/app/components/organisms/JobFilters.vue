<script setup lang="ts">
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
  sort = field('sort'),
  available = field('available_only')
</script>
<template>
  <details class="w-full rounded-lg border bg-card px-4 py-3 text-sm">
    <summary class="cursor-pointer font-medium">Filter und Sortierung</summary>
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
        >Sortierung<Select v-model="sort">
          <option value="soonest">Nächster Termin</option>
          <option value="newest">Neueste zuerst</option>
          <option value="oldest">Älteste zuerst</option>
          <option value="duration_asc">Kürzeste zuerst</option>
          <option value="title">Titel</option>
          <option value="customer_asc">Auftraggeber</option>
        </Select></label
      >
    </div>
    <p v-if="invalid" role="alert" class="mt-2 text-danger">
      Das Enddatum muss am oder nach dem Startdatum liegen.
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
  </details>
</template>
