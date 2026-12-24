<script setup lang="ts">
import { X } from 'lucide-vue-next'
import Disclosure from '~/components/ui/Disclosure.vue'
import { computed } from 'vue'
import Badge from '~/components/ui/Badge.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Button from '~/components/ui/Button.vue'
import { defaultJobFilters, jobStatus, type JobFilters } from '~/lib/jobs'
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
const deliveryLabels: Record<string, string> = {
  online: 'Online',
  onsite: 'Vor Ort',
  hybrid: 'Hybrid',
  mixed: 'Gemischt',
}
const unitLabels: Record<string, string> = {
  per_day: 'Tag',
  per_hour: 'Stunde',
  per_teaching_unit: 'Unterrichtseinheit',
  fixed_total: 'Pauschal',
}
const sortLabels: Record<string, string> = {
  soonest: 'Nächster Termin',
  newest: 'Neueste zuerst',
  oldest: 'Älteste zuerst',
  duration_asc: 'Kürzeste zuerst',
  title: 'Titel',
  total_asc: 'Gesamtbetrag aufsteigend',
  total_desc: 'Gesamtbetrag absteigend',
  rate_asc: 'Satz aufsteigend',
  rate_desc: 'Satz absteigend',
  topic_de_asc: 'Thema (DE)',
  topic_en_asc: 'Thema (EN)',
  customer_asc: 'Auftraggeber',
}
const activeChips = computed(() => {
  const f = filters.value
  const chips: { key: keyof JobFilters; label: string }[] = []
  if (f.customer.trim()) chips.push({ key: 'customer', label: `Auftraggeber: ${f.customer.trim()}` })
  if (f.from) chips.push({ key: 'from', label: `Ab: ${f.from}` })
  if (f.to) chips.push({ key: 'to', label: `Bis: ${f.to}` })
  if (f.delivery) chips.push({ key: 'delivery', label: deliveryLabels[f.delivery] ?? f.delivery })
  if (f.status)
    chips.push({
      key: 'status',
      label: `Status: ${(jobStatus as Record<string, string>)[f.status] ?? f.status}`,
    })
  if (f.currency) chips.push({ key: 'currency', label: `Währung: ${f.currency}` })
  if (f.unit) chips.push({ key: 'unit', label: `Einheit: ${unitLabels[f.unit] ?? f.unit}` })
  for (const [k, label] of Object.entries(bounds) as [keyof typeof bounds, string][]) {
    if (f[k] !== null) chips.push({ key: k, label: `${label}: ${f[k]}` })
  }
  if (f.zone && f.zone !== defaultJobFilters.zone) chips.push({ key: 'zone', label: `Zeitzone: ${f.zone}` })
  if (f.sort && f.sort !== defaultJobFilters.sort)
    chips.push({ key: 'sort', label: `Sortierung: ${sortLabels[f.sort] ?? f.sort}` })
  if (f.available_only) chips.push({ key: 'available_only', label: 'Nur verfügbar' })
  return chips
})
function clearFilter(key: keyof JobFilters) {
  filters.value = { ...filters.value, [key]: defaultJobFilters[key] }
}
function amount(key: keyof typeof bounds, raw: unknown) {
  filters.value = { ...filters.value, [key]: String(raw ?? '').trim() === '' ? null : Number(raw) }
}
</script>
<template>
  <div class="grid min-w-0 gap-2">
    <div v-if="activeChips.length" class="flex flex-wrap items-center gap-1.5" aria-label="Aktive Filter">
      <Button
        v-for="chip in activeChips"
        :key="chip.key"
        type="button"
        variant="secondary"
        size="sm"
        shape="pill"
        class="h-7 max-w-full gap-1 px-2.5 text-xs"
        :aria-label="`Filter entfernen: ${chip.label}`"
        @click="clearFilter(chip.key)"
      >
        <span class="min-w-0 truncate">{{ chip.label }}</span>
        <X class="size-3 shrink-0" aria-hidden="true" />
      </Button>
    </div>
    <Disclosure class="w-full min-w-0 text-sm" trigger-class="font-medium" label="Filter und Sortierung">
      <template #summary>
        <span class="inline-flex flex-wrap items-center gap-2">
          <span>Filter und Sortierung</span>
          <Badge v-if="activeChips.length" variant="info" class="tabular-nums">
            {{ activeChips.length }} aktiv
          </Badge>
        </span>
      </template>
      <div class="mt-4 grid min-w-0 gap-3 sm:grid-cols-2 lg:grid-cols-3">
        <label class="grid min-w-0 gap-1"
          >Auftraggeber<Input v-model="customer" maxlength="120" type="search" placeholder="Name"
        /></label>
        <label class="grid min-w-0 gap-1"
          >Von<Input type="date" v-model="from" :aria-invalid="invalid"
        /></label>
        <label class="grid min-w-0 gap-1"
          >Bis<Input type="date" v-model="to" :aria-invalid="invalid"
        /></label>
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
      <p v-if="invalid" role="alert" class="mt-2 text-danger wrap-anywhere">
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
  </div>
</template>
