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
import { analyticsPresets, staffAnalyticsPresets, type AnalyticsPreset } from '../../../shared/finance/period'
import { financeCurrencies } from '~/lib/finance'
import type { FinanceScope } from '~/lib/finance-routes'
import { learningReportStatus, type AnalyticsCurrency } from '~/lib/finance-report-schema'
import FinanceExportMenu, { type FinanceExportOption } from '~/components/molecules/FinanceExportMenu.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import SearchField from '~/components/atoms/SearchField.vue'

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

const statusLabels = {
  all: 'Alle Kurse',
  draft: 'Entwurf',
  running: 'Laufend',
  upcoming: 'Anstehend',
  finished: 'Abgeschlossen',
  archived: 'Archiviert',
}
</script>
<template>
  <Card v-if="showForm" accent="lilac" class="space-y-3 rounded-2xl p-4">
    <form class="flex flex-wrap items-end gap-3 text-sm" @submit.prevent="emit('submit')">
      <label class="grid min-w-0 flex-1 basis-44 gap-1 font-medium">
        Zeitraum
        <Select
          :model-value="selectedPreset"
          aria-label="Schnellauswahl Zeitraum"
          :disabled="busy"
          @update:model-value="onPresetChange"
        >
          <option value="">Benutzerdefiniert</option>
          <option v-for="entry in quickPeriods" :key="entry.id" :value="'quick:' + entry.id">
            {{ entry.label }}
          </option>
          <option v-for="preset in presetOptions" :key="preset" :value="'preset:' + preset">
            {{ presets[preset] }}
          </option>
        </Select>
      </label>
      <label class="grid min-w-0 flex-1 basis-36 gap-1 font-medium"
        >Von<Input
          type="date"
          :model-value="filter.from"
          :disabled="busy"
          required
          @update:model-value="
            (val) => {
              selectedPreset = ''
              emit('updateFilter', { from: val ?? '' })
            }
          "
      /></label>
      <label class="grid min-w-0 flex-1 basis-36 gap-1 font-medium"
        >Bis einschließlich<Input
          type="date"
          :model-value="filter.through"
          :disabled="busy"
          required
          @update:model-value="
            (val) => {
              selectedPreset = ''
              emit('updateFilter', { through: val ?? '' })
            }
          "
      /></label>
      <label v-if="orgs.length" class="grid min-w-0 flex-1 basis-52 gap-1 font-medium"
        >Firma<Select
          :model-value="filter.organisation"
          :disabled="busy"
          @update:model-value="emit('updateFilter', { organisation: $event ?? '' })"
          ><option v-if="scope === 'staff'" value="">Alle Firmen</option>
          <option v-for="org in orgs" :key="org.id" :value="org.id">{{ org.name }}</option></Select
        ></label
      >
      <template v-if="learning">
        <Select
          class="max-w-52"
          :model-value="filter.status"
          aria-label="Kursstatus"
          :disabled="busy"
          @update:model-value="emit('updateFilter', { status: $event ?? 'all' })"
          ><option v-for="item in learningReportStatus.options" :key="item" :value="item">
            {{ statusLabels[item] }}
          </option></Select
        >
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
      <label v-else class="grid gap-1 font-medium"
        >Währung<Select
          :model-value="currency"
          @update:model-value="emit('update:currency', ($event ?? 'EUR') as AnalyticsCurrency)"
          ><option v-for="code in financeCurrencies" :key="code">{{ code }}</option></Select
        ></label
      >
      <Button type="submit" shape="pill" :disabled="busy || !valid">Bericht laden</Button>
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
  </Card>
</template>
