<script setup lang="ts">
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { computed } from 'vue'
import { defaultJobFilters, jobStatus, type JobFilters } from '~/lib/jobs'
import { financeCurrencies } from '~/lib/finance'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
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
const deliveryItems = [
  selectItem('Alle Formate', ''),
  ...Object.entries(deliveryLabels).map(([value, label]) => selectItem(label, value)),
]
const statusItems = [
  selectItem('Alle Status', ''),
  ...Object.entries(jobStatus).map(([value, label]) => selectItem(label, value)),
]
const currencyItems = [
  selectItem('Alle Währungen', ''),
  ...financeCurrencies.map((code) => selectItem(code, code)),
]
const unitItems = [
  selectItem('Alle Einheiten', ''),
  ...Object.entries(unitLabels).map(([value, label]) => selectItem(label, value)),
]
const sortItems = Object.entries(sortLabels).map(([value, label]) => ({ value, label }))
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
      <UButton
        v-for="chip in activeChips"
        :key="chip.key"
        type="button"
        color="neutral"
        variant="soft"
        size="sm"
        class="h-7 max-w-full gap-1 rounded-full px-2.5 text-xs"
        :aria-label="`Filter entfernen: ${chip.label}`"
        @click="clearFilter(chip.key)"
      >
        <span class="min-w-0 truncate">{{ chip.label }}</span>
        <UIcon name="i-lucide-x" class="size-3 shrink-0" aria-hidden="true" />
      </UButton>
    </div>
    <PortalDisclosure
      class="w-full min-w-0 text-sm"
      trigger-class="font-medium"
      label="Filter und Sortierung"
    >
      <template #summary>
        <span class="inline-flex flex-wrap items-center gap-2">
          <span>Filter und Sortierung</span>
          <UBadge v-if="activeChips.length" color="info" variant="soft" class="tabular-nums">
            {{ activeChips.length }} aktiv
          </UBadge>
        </span>
      </template>
      <div class="mt-4 grid min-w-0 gap-3 sm:grid-cols-2 lg:grid-cols-3">
        <label class="grid min-w-0 gap-1"
          >Auftraggeber<UInput v-model="customer" maxlength="120" type="search" placeholder="Name"
        /></label>
        <label class="grid min-w-0 gap-1"
          >Von<UInput type="date" v-model="from" :aria-invalid="invalid"
        /></label>
        <label class="grid min-w-0 gap-1"
          >Bis<UInput type="date" v-model="to" :aria-invalid="invalid"
        /></label>
        <label class="grid min-w-0 gap-1"
          >Durchführung<USelect
            :model-value="toSelectValue(delivery)"
            :items="deliveryItems"
            value-key="value"
            label-key="label"
            @update:model-value="delivery = fromSelectValue($event)"
        /></label>
        <label class="grid min-w-0 gap-1"
          >Status<USelect
            :model-value="toSelectValue(status)"
            :items="statusItems"
            value-key="value"
            label-key="label"
            @update:model-value="status = fromSelectValue($event)"
        /></label>
        <label class="grid min-w-0 gap-1"
          >Währung<USelect
            :model-value="toSelectValue(currency)"
            :items="currencyItems"
            value-key="value"
            label-key="label"
            @update:model-value="currency = fromSelectValue($event)"
        /></label>
        <label class="grid min-w-0 gap-1"
          >Abrechnungseinheit<USelect
            :model-value="toSelectValue(unit)"
            :items="unitItems"
            value-key="value"
            label-key="label"
            @update:model-value="unit = fromSelectValue($event)"
        /></label>
        <label v-for="(label, key) in bounds" :key="key" class="grid min-w-0 gap-1"
          >{{ label
          }}<UInput
            type="number"
            step="any"
            min="0"
            max="1000000000"
            :model-value="filters[key] === null ? '' : String(filters[key])"
            @update:model-value="amount(key, $event)"
        /></label>
        <label class="grid min-w-0 gap-1">Zeitzone<UInput v-model="zone" required /></label>
        <label class="grid min-w-0 gap-1"
          >Sortierung<USelect v-model="sort" :items="sortItems" value-key="value" label-key="label"
        /></label>
      </div>
      <p v-if="invalid" role="alert" class="mt-2 text-danger wrap-anywhere">
        Datumsbereich, Zeitzone und Grenzen prüfen. Beträge erfordern eine Währung, Sätze auch die
        Abrechnungseinheit.
      </p>
      <div class="mt-3 flex flex-wrap gap-2">
        <UButton
          color="neutral"
          :variant="available ? 'soft' : 'outline'"
          :aria-pressed="available"
          @click="available = !available"
          >Nur verfügbare Aufträge</UButton
        >
        <UButton color="neutral" variant="ghost" @click="$emit('reset')">Zurücksetzen</UButton>
        <UButton type="submit" :disabled="invalid">Filter anwenden</UButton>
      </div>
    </PortalDisclosure>
  </div>
</template>
