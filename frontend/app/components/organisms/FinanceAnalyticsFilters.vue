<script setup lang="ts">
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

defineProps<{
  scope: FinanceScope
  learning: boolean
  busy: boolean
  valid: boolean
  showForm: boolean
  canExport: boolean
  orgs: { id: string; name: string }[]
  filter: AnalyticsFilter
  currency: AnalyticsCurrency
}>()

const emit = defineEmits<{
  preset: [preset: AnalyticsPreset]
  updateFilter: [patch: Partial<AnalyticsFilter>]
  'update:currency': [value: AnalyticsCurrency]
  submit: []
  export: [format: 'csv' | 'json' | 'xlsx' | 'print']
}>()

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
    <div class="flex flex-wrap gap-1.5">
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
  </Card>
  <div v-if="canExport" class="flex flex-wrap gap-2">
    <ExportButton format="csv" class="rounded-full" @click="emit('export', 'csv')">{{
      learning ? 'Aktuelle Seite als CSV' : 'Bericht als CSV'
    }}</ExportButton>
    <ExportButton v-if="learning" format="xlsx" class="rounded-full" @click="emit('export', 'xlsx')"
      >Aktuelle Seite als XLSX</ExportButton
    >
    <ExportButton v-if="learning" format="print" class="rounded-full" @click="emit('export', 'print')"
      >Aktuelle Seite drucken</ExportButton
    >
    <ExportButton v-if="!learning" format="json" class="rounded-full" @click="emit('export', 'json')"
      >Bericht als JSON</ExportButton
    >
  </div>
</template>
