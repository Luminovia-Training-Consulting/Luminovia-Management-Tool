<script setup lang="ts">
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { computed, nextTick, ref } from 'vue'
import { defaultJobFilters, jobStatus, type JobFilters } from '~/lib/jobs'
import { financeCurrencies } from '~/lib/finance'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { jobFiltersSchema } from '../../../shared/jobs/discovery-schema'

const props = defineProps<{ invalid: boolean }>()
const emit = defineEmits<{ reset: []; apply: [] }>()
const filters = defineModel<JobFilters>({ required: true })
const rootEl = ref<HTMLElement>()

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
function validateFilters(candidate: JobFilters) {
  return jobFiltersSchema.safeParse({
    ...candidate,
    customer: candidate.customer.trim(),
  })
}
const parsedFilters = computed(() => validateFilters(filters.value))
const isInvalid = computed(() => props.invalid || !parsedFilters.value.success)
const validationMessage = computed(() => {
  const parsed = parsedFilters.value
  if (parsed.success) {
    return props.invalid
      ? 'Datumsbereich, Zeitzone und Grenzen prüfen. Beträge erfordern eine Währung, Sätze auch die Abrechnungseinheit.'
      : ''
  }
  const issues = new Set(parsed.error.issues.map((issue) => issue.message))
  const parts: string[] = []
  if (issues.has('currencyRequired'))
    parts.push('Beträge und betragsbezogene Sortierung erfordern eine Währung.')
  if (issues.has('unitRequired'))
    parts.push('Sätze und satzbezogene Sortierung erfordern eine Abrechnungseinheit.')
  if (issues.has('rangeInvalid')) parts.push('Datumsbereich, Grenzen oder Themenauswahl sind ungültig.')
  if (parsed.error.issues.some((issue) => issue.path[0] === 'zone'))
    parts.push('Bitte eine gültige IANA-Zeitzone eingeben.')
  return (
    parts.join(' ') ||
    'Datumsbereich, Zeitzone und Grenzen prüfen. Beträge erfordern eine Währung, Sätze auch die Abrechnungseinheit.'
  )
})
const activeChips = computed(() => {
  const f = filters.value
  const chips: { key: keyof JobFilters; label: string }[] = []
  if (f.customer.trim()) chips.push({ key: 'customer', label: `Auftraggeber: ${f.customer.trim()}` })
  if (f.from) chips.push({ key: 'from', label: `Ab: ${f.from}` })
  if (f.to) chips.push({ key: 'to', label: `Bis: ${f.to}` })
  if (f.topic_ids.length) {
    chips.push({
      key: 'topic_ids',
      label: f.topic_ids.length === 1 ? 'Thema: 1 ausgewählt' : `Themen: ${f.topic_ids.length} ausgewählt`,
    })
  }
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
function triggerLoadIfValid(nextFilters: JobFilters) {
  if (!validateFilters(nextFilters).success) return
  void nextTick(() => {
    if (props.invalid || !validateFilters(filters.value).success) return
    emit('apply')
    const formEl = rootEl.value?.closest('form')
    if (formEl) formEl.requestSubmit()
  })
}
function clearFilter(key: keyof JobFilters) {
  const fallback = key === 'topic_ids' ? [] : defaultJobFilters[key]
  const nextFilters = { ...filters.value, [key]: fallback }
  filters.value = nextFilters
  triggerLoadIfValid(nextFilters)
}
function handleReset() {
  filters.value = { ...defaultJobFilters, topic_ids: [] }
  emit('reset')
}
function amount(key: keyof typeof bounds, raw: unknown) {
  filters.value = { ...filters.value, [key]: String(raw ?? '').trim() === '' ? null : Number(raw) }
}
</script>
<template>
  <div ref="rootEl" class="grid min-w-0 gap-2">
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
      <UButton
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        class="h-7 rounded-full px-2.5 text-xs"
        @click="handleReset"
      >
        Zurücksetzen
      </UButton>
    </div>
    <UAlert v-if="isInvalid" color="error" variant="subtle" role="alert" :description="validationMessage" />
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
          >Von<UInput type="date" v-model="from" :aria-invalid="isInvalid"
        /></label>
        <label class="grid min-w-0 gap-1"
          >Bis<UInput type="date" v-model="to" :aria-invalid="isInvalid"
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
        <label class="grid min-w-0 gap-1"
          >Zeitzone<UInput v-model="zone" :aria-invalid="isInvalid" required
        /></label>
        <label class="grid min-w-0 gap-1"
          >Sortierung<USelect v-model="sort" :items="sortItems" value-key="value" label-key="label"
        /></label>
      </div>
      <div class="mt-3 flex flex-wrap gap-2">
        <UButton
          type="button"
          color="neutral"
          :variant="available ? 'soft' : 'outline'"
          :aria-pressed="available"
          @click="available = !available"
          >Nur verfügbare Aufträge</UButton
        >
        <UButton type="button" color="neutral" variant="ghost" @click="handleReset">Zurücksetzen</UButton>
        <UButton type="submit" :disabled="invalid">Filter anwenden</UButton>
      </div>
    </PortalDisclosure>
  </div>
</template>
