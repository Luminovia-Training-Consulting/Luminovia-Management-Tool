<script setup lang="ts">
import { DateTime } from 'luxon'
import { analyticsPresets, staffAnalyticsPresets, type AnalyticsPreset } from '../../../shared/finance/period'
import { financeCurrencies } from '~/lib/finance'
import type { FinanceScope } from '~/lib/finance-routes'
import { learningReportStatus, type AnalyticsCurrency } from '~/lib/finance-report-schema'
import ExportButton from '~/components/atoms/ExportButton.vue'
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

type QuickPeriod = '3m' | '6m' | '12m' | 'currentYear' | '24m'

withDefaults(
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

const quickPeriods: readonly { id: QuickPeriod; label: string }[] = [
  { id: '3m', label: '3M' },
  { id: '6m', label: '6M' },
  { id: 'currentYear', label: 'Aktuelles Jahr' },
  { id: '24m', label: '24M' },
]

function applyQuickPeriod(period: QuickPeriod) {
  const now = DateTime.now()
  if (period === 'currentYear') {
    emit('updateFilter', {
      from: now.startOf('year').toISODate() ?? '',
      through: now.endOf('year').toISODate() ?? '',
    })
    emit('submit')
    return
  }
  const monthCount = period === '3m' ? 3 : period === '6m' ? 6 : period === '12m' ? 12 : 24
  let from = now.startOf('month').minus({ months: monthCount - 1 })
  // Keep inclusive window strictly below the API's 731-day cap.
  if (now.diff(from, 'days').days >= 730) from = now.minus({ days: 730 })
  emit('updateFilter', {
    from: from.toISODate() ?? '',
    through: now.toISODate() ?? '',
  })
  emit('submit')
}

const presets = {
  around: 'Rund um heute',
  historyYear: 'Letzte 12 Monate',
  nextQuarter: 'Nächste 90 Tage',
  nextCalendarYear: 'Nächstes Jahr',
  yearToDate: 'Seit Jahresbeginn',
  previousQuarter: 'Vorheriges Quartal',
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
    <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Schnellauswahl Zeitraum">
      <Button
        v-for="entry in quickPeriods"
        :key="entry.id"
        size="sm"
        variant="outline"
        shape="pill"
        :disabled="busy"
        @click="applyQuickPeriod(entry.id)"
        >{{ entry.label }}</Button
      >
      <span class="mx-1 hidden h-4 w-px bg-hairline sm:inline-block" aria-hidden="true" />
      <Button
        v-for="preset in scope === 'staff'
          ? [...analyticsPresets, ...staffAnalyticsPresets]
          : analyticsPresets"
        :key="preset"
        size="sm"
        variant="tinted"
        shape="pill"
        :disabled="busy"
        @click="emit('preset', preset)"
        >{{ presets[preset] }}</Button
      >
    </div>
    <form class="flex flex-wrap items-end gap-3 text-sm" @submit.prevent="emit('submit')">
      <label class="grid min-w-0 flex-1 basis-36 gap-1 font-medium"
        >Von<Input
          type="date"
          :model-value="filter.from"
          :disabled="busy"
          required
          @update:model-value="emit('updateFilter', { from: $event ?? '' })"
      /></label>
      <label class="grid min-w-0 flex-1 basis-36 gap-1 font-medium"
        >Bis einschließlich<Input
          type="date"
          :model-value="filter.through"
          :disabled="busy"
          required
          @update:model-value="emit('updateFilter', { through: $event ?? '' })"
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
    </form>
    <div
      v-if="showExport"
      class="flex flex-wrap items-center justify-between gap-2 border-t border-hairline/80 pt-3"
    >
      <div class="flex flex-wrap gap-2">
        <ExportButton
          format="csv"
          class="rounded-full"
          :disabled="!canExport"
          @click="emit('export', 'csv')"
          >{{ learning ? 'Aktuelle Seite als CSV' : 'Bericht als CSV' }}</ExportButton
        >
        <ExportButton
          format="xlsx"
          class="rounded-full"
          :disabled="!canExport"
          @click="emit('export', 'xlsx')"
          >{{ learning ? 'Aktuelle Seite als XLSX' : 'Bericht als XLSX' }}</ExportButton
        >
        <ExportButton
          format="print"
          class="rounded-full"
          :disabled="!canExport"
          @click="emit('export', 'print')"
          >{{ learning ? 'Aktuelle Seite drucken' : 'Bericht drucken' }}</ExportButton
        >
        <ExportButton
          v-if="!learning"
          format="json"
          class="rounded-full"
          :disabled="!canExport"
          @click="emit('export', 'json')"
          >Bericht als JSON</ExportButton
        >
      </div>
      <span v-if="modified" class="text-xs text-muted-foreground">
        Filter geändert — Bericht neu laden für aktuellen Export.
      </span>
    </div>
  </Card>
</template>
