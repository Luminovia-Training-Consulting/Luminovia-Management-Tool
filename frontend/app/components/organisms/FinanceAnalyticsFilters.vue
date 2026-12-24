<script setup lang="ts">
import {
  differenceInCalendarDays,
  endOfYear,
  format,
  startOfMonth,
  startOfYear,
  subDays,
  subMonths,
} from 'date-fns'
import { computed, ref } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import FinanceExportMenu, { type FinanceExportOption } from '~/components/molecules/FinanceExportMenu.vue'
import { financeCurrencies } from '~/lib/finance'
import { learningReportStatus, type AnalyticsCurrency } from '~/lib/finance-report-schema'
import type { FinanceScope } from '~/lib/finance-routes'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import { analyticsPresets, staffAnalyticsPresets, type AnalyticsPreset } from '../../../shared/finance/period'

type AnalyticsFilter = {
  from: string
  through: string
  organisation: string
  status: string
  search: string
}

type QuickPeriod = '3m' | '6m' | 'currentYear' | '24m'

const props = withDefaults(
  defineProps<{
    scope: FinanceScope
    learning: boolean
    busy: boolean
    valid: boolean
    showForm: boolean
    canExport: boolean
    showExport?: boolean
    modified?: boolean
    orgs: { id: string; name: string }[]
    filter: AnalyticsFilter
    currency: AnalyticsCurrency
  }>(),
  {
    showExport: true,
    modified: false,
  },
)

const emit = defineEmits<{
  preset: [preset: AnalyticsPreset]
  updateFilter: [patch: Partial<AnalyticsFilter>]
  'update:currency': [value: AnalyticsCurrency]
  submit: []
  export: [format: 'csv' | 'json' | 'xlsx' | 'print']
}>()

const selectedPreset = ref('')

const presets: Record<AnalyticsPreset, string> = {
  around: 'Rund um heute',
  historyYear: 'Letzte 12 Monate',
  nextQuarter: 'Nächste 90 Tage',
  nextCalendarYear: 'Nächstes Jahr',
  yearToDate: 'Seit Jahresbeginn',
  previousQuarter: 'Vorheriges Quartal',
}

const quickPeriods: readonly { id: QuickPeriod; label: string }[] = [
  { id: '3m', label: 'Letzte 3 Monate' },
  { id: '6m', label: 'Letzte 6 Monate' },
  { id: 'currentYear', label: 'Aktuelles Jahr' },
  { id: '24m', label: 'Letzte 24 Monate' },
]

const presetOptions = computed(() =>
  props.scope === 'staff' ? [...analyticsPresets, ...staffAnalyticsPresets] : analyticsPresets,
)

const presetItems = computed<PortalSelectItem[]>(() => [
  selectItem('Benutzerdefiniert', ''),
  ...quickPeriods.map((entry) => selectItem(entry.label, 'quick:' + entry.id)),
  ...presetOptions.value.map((preset) => selectItem(presets[preset], 'preset:' + preset)),
])

const orgItems = computed<PortalSelectItem[]>(() => [
  ...(props.scope === 'staff' ? [selectItem('Alle Firmen', '')] : []),
  ...props.orgs.map((org) => selectItem(org.name, org.id)),
])

const statusLabels = {
  all: 'Alle Kurse',
  draft: 'Entwurf',
  running: 'Laufend',
  upcoming: 'Anstehend',
  finished: 'Abgeschlossen',
  archived: 'Archiviert',
}

const statusItems: PortalSelectItem[] = learningReportStatus.options.map((item) =>
  selectItem(statusLabels[item], item),
)

const currencyItems: PortalSelectItem[] = financeCurrencies.map((code) => selectItem(code, code))

function applyQuickPeriod(period: QuickPeriod) {
  const today = new Date()
  const now = new Date(today.getFullYear(), today.getMonth(), today.getDate(), 12)
  if (period === 'currentYear') {
    emit('updateFilter', {
      from: format(startOfYear(now), 'yyyy-MM-dd'),
      through: format(endOfYear(now), 'yyyy-MM-dd'),
    })
    emit('submit')
    return
  }
  const monthCount = period === '3m' ? 3 : period === '6m' ? 6 : 24
  let from = subMonths(startOfMonth(now), monthCount - 1)
  // Keep inclusive window strictly below the API's 731-day cap.
  if (differenceInCalendarDays(now, from) >= 730) from = subDays(now, 730)
  emit('updateFilter', {
    from: format(from, 'yyyy-MM-dd'),
    through: format(now, 'yyyy-MM-dd'),
  })
  emit('submit')
}

function onPresetChange(raw: string | undefined) {
  selectedPreset.value = raw ?? ''
  if (!raw) return
  if (raw.startsWith('quick:')) {
    applyQuickPeriod(raw.slice(6) as QuickPeriod)
  } else if (raw.startsWith('preset:')) {
    emit('preset', raw.slice(7) as AnalyticsPreset)
  }
}

const exportOptions = computed<FinanceExportOption[]>(() =>
  props.learning ? ['csv', 'xlsx', 'print'] : ['csv', 'xlsx', 'json', 'print'],
)

function onExportSelect(format: FinanceExportOption) {
  if (format === 'csv' || format === 'xlsx' || format === 'json' || format === 'print') {
    emit('export', format)
  }
}
</script>
<template>
  <UCard v-if="showForm" :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'space-y-3 p-4' }">
    <form class="flex flex-wrap items-end gap-3 text-sm" @submit.prevent="emit('submit')">
      <label class="grid min-w-0 flex-1 basis-44 gap-1 font-medium">
        Zeitraum
        <USelect
          :model-value="toSelectValue(selectedPreset)"
          :items="presetItems"
          value-key="value"
          label-key="label"
          aria-label="Schnellauswahl Zeitraum"
          :disabled="busy"
          class="w-full"
          @update:model-value="onPresetChange(fromSelectValue($event))"
        />
      </label>
      <label class="grid min-w-0 flex-1 basis-36 gap-1 font-medium">
        Von
        <UInput
          type="date"
          :model-value="filter.from"
          :disabled="busy"
          required
          class="w-full"
          @update:model-value="
            (val) => {
              selectedPreset = ''
              emit('updateFilter', { from: String(val ?? '') })
            }
          "
        />
      </label>
      <label class="grid min-w-0 flex-1 basis-36 gap-1 font-medium">
        Bis einschließlich
        <UInput
          type="date"
          :model-value="filter.through"
          :disabled="busy"
          required
          class="w-full"
          @update:model-value="
            (val) => {
              selectedPreset = ''
              emit('updateFilter', { through: String(val ?? '') })
            }
          "
        />
      </label>
      <label v-if="orgs.length" class="grid min-w-0 flex-1 basis-52 gap-1 font-medium">
        Firma
        <USelect
          :model-value="toSelectValue(filter.organisation)"
          :items="orgItems"
          value-key="value"
          label-key="label"
          :disabled="busy"
          class="w-full"
          @update:model-value="emit('updateFilter', { organisation: fromSelectValue($event) })"
        />
      </label>
      <template v-if="learning">
        <USelect
          class="max-w-52"
          :model-value="filter.status"
          :items="statusItems"
          value-key="value"
          label-key="label"
          aria-label="Kursstatus"
          :disabled="busy"
          @update:model-value="emit('updateFilter', { status: fromSelectValue($event) || 'all' })"
        />
        <SearchField
          class="min-w-0 flex-1 basis-48"
          :model-value="filter.search"
          label="Kurs suchen"
          placeholder="Kurs suchen"
          maxlength="100"
          :disabled="busy"
          @update:model-value="emit('updateFilter', { search: $event ?? '' })"
        />
      </template>
      <label v-else class="grid gap-1 font-medium">
        Währung
        <USelect
          :model-value="currency"
          :items="currencyItems"
          value-key="value"
          label-key="label"
          @update:model-value="
            emit('update:currency', (fromSelectValue($event) || 'EUR') as AnalyticsCurrency)
          "
        />
      </label>
      <UButton type="submit" class="rounded-full" :disabled="busy || !valid">Bericht laden</UButton>
      <FinanceExportMenu
        v-if="showExport"
        :options="exportOptions"
        :disabled="!canExport"
        @select="onExportSelect"
      />
    </form>
    <p v-if="showExport && modified" class="text-xs text-muted-foreground">
      Filter geändert — Bericht neu laden für aktuellen Export.
    </p>
  </UCard>
</template>
