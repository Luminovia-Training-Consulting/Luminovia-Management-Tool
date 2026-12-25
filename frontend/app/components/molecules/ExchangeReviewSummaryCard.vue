<script setup lang="ts">
import SearchField from '~/components/atoms/SearchField.vue'
import ActiveFilterChips, { type ActiveFilterChip } from '~/components/molecules/ActiveFilterChips.vue'
import type { ReviewStatusFilter } from '~/composables/courses/useExchangeReviewFilters'
import type { PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  kpis: { total: number; ready: number; skipped: number; imported: number; failed: number }
  selectedCount: number
  filteredCount: number
  statusFilter: ReviewStatusFilter
  statusFilterItems: PortalSelectItem[]
  activeFilterChips: ActiveFilterChip[]
}>()

const search = defineModel<string>('search', { required: true })

const emit = defineEmits<{
  statusFilterChange: [value: unknown]
  exportCsv: []
  removeChip: [key: string]
  resetFilters: []
}>()
</script>
<template>
  <UCard :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'grid min-w-0 gap-3' }">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex flex-wrap items-center gap-1.5" aria-label="Import-Kennzahlen">
        <UBadge color="neutral" variant="outline" class="tabular-nums">Gesamt: {{ kpis.total }}</UBadge>
        <UBadge color="neutral" variant="soft" class="tabular-nums">Bereit: {{ kpis.ready }}</UBadge>
        <UBadge v-if="selectedCount" color="info" variant="subtle" class="tabular-nums">
          Markiert: {{ selectedCount }}
        </UBadge>
        <UBadge v-if="kpis.imported" color="success" variant="subtle" class="tabular-nums">
          Importiert: {{ kpis.imported }}
        </UBadge>
        <UBadge v-if="kpis.failed" color="error" variant="subtle" class="tabular-nums">
          Fehlgeschlagen: {{ kpis.failed }}
        </UBadge>
      </div>
      <UButton
        size="sm"
        color="neutral"
        variant="outline"
        icon="i-lucide-download"
        class="rounded-full"
        :disabled="!filteredCount"
        @click="emit('exportCsv')"
      >
        {{
          selectedCount
            ? `Auswahl CSV (${selectedCount})`
            : kpis.imported || kpis.failed
              ? 'Ergebnis CSV'
              : 'Übersicht CSV'
        }}
      </UButton>
    </div>
    <div class="grid gap-2 sm:grid-cols-[minmax(0,1fr)_auto]">
      <SearchField
        v-model="search"
        label="Prüfliste durchsuchen"
        placeholder="Titel, Datei, Unternehmen oder Dozent"
      />
      <USelect
        :model-value="statusFilter"
        :items="statusFilterItems"
        value-key="value"
        label-key="label"
        aria-label="Prüfstatus filtern"
        @update:model-value="emit('statusFilterChange', $event)"
      />
    </div>
    <ActiveFilterChips
      :chips="activeFilterChips"
      @remove="emit('removeChip', $event)"
      @reset="emit('resetFilters')"
    />
  </UCard>
</template>
