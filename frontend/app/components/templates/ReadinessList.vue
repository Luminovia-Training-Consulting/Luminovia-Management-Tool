<script setup lang="ts">
import { computed, ref } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ReadinessCardsGrid from '~/components/organisms/ReadinessCardsGrid.vue'
import ReadinessFallbackGrid from '~/components/organisms/ReadinessFallbackGrid.vue'
import ReadinessFiltersCard from '~/components/organisms/ReadinessFiltersCard.vue'
import { useReadinessList } from '~/composables/readiness/useReadinessList'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { readinessOverview } from '~/lib/course-readiness'

const portal = usePortal()
const { session } = usePortalAuth()
const past = ref(false)
const { value, status, reload } = useCourseQuery(
  () => String(past.value),
  (ctx) => readinessOverview(ctx, past.value),
  { cacheKey: 'readiness-overview' },
)
const needsFallback = computed(() => Array.isArray(value.value) && value.value.length === 0)
const { roles } = useSessionRoles(() => needsFallback.value)

const {
  actorId,
  own,
  search,
  statusFilter,
  companyFilter,
  responsibleFilter,
  checkFilter,
  sortBy,
  filterOpen,
  selectionMode,
  selectedIds,
  filterPresets,
  presetName,
  saveCurrentPreset,
  applyPreset,
  removePreset,
  popoverFilterCount,
  isClient,
  fallbackLoading,
  kpis,
  companies,
  responsibleOptions,
  checkOptions,
  rows,
  filteredFallbackRuns,
  hasExportableRows,
  activeFilters,
  activeFilterChips,
  removeFilter,
  resetFilters,
  toggleStatusKpi,
  setNextShiftKey,
  toggleSelect,
  selectAllVisible,
  clearSelection,
  exportReadinessCsv,
  companyFilterItems,
  responsibleFilterItems,
  checkFilterItems,
  sortByItems,
  onSortByChange,
} = useReadinessList({ portal, session, past, value, needsFallback, roles })
</script>

<template>
  <ReadinessFiltersCard
    v-model:search="search"
    v-model:company-filter="companyFilter"
    v-model:responsible-filter="responsibleFilter"
    v-model:check-filter="checkFilter"
    v-model:own="own"
    v-model:past="past"
    v-model:filter-open="filterOpen"
    v-model:preset-name="presetName"
    v-model:selection-mode="selectionMode"
    :has-values="Boolean(value?.length)"
    :has-rows="Boolean(rows?.length)"
    :actor-id="actorId"
    :kpis="kpis"
    :status-filter="statusFilter"
    :sort-by="sortBy"
    :popover-filter-count="popoverFilterCount"
    :company-count="companies.length"
    :has-responsible-options="responsibleOptions.length > 0"
    :has-check-options="checkOptions.length > 0"
    :company-filter-items="companyFilterItems"
    :responsible-filter-items="responsibleFilterItems"
    :check-filter-items="checkFilterItems"
    :sort-by-items="sortByItems"
    :filter-presets="filterPresets"
    :selected-count="selectedIds.length"
    :has-exportable-rows="hasExportableRows"
    :active-filter-chips="activeFilterChips"
    @toggle-status="toggleStatusKpi"
    @sort-change="onSortByChange"
    @save-preset="saveCurrentPreset"
    @apply-preset="applyPreset"
    @remove-preset="removePreset"
    @remove-filter="removeFilter"
    @reset-filters="resetFilters"
    @select-all="selectAllVisible"
    @clear-selection="clearSelection"
    @export-csv="exportReadinessCsv"
    @reload="reload"
  />
  <AsyncState
    v-if="!rows || (needsFallback && fallbackLoading)"
    :state="!rows ? status : 'loading'"
    variant="cards"
    :count="4"
    @retry="reload"
  />
  <ReadinessFallbackGrid
    v-else-if="!rows.length && isClient && filteredFallbackRuns.length"
    :runs="filteredFallbackRuns"
  />
  <div v-else-if="!rows.length" class="grid justify-items-center gap-3 py-4">
    <AsyncState
      state="empty"
      :message="
        value?.length
          ? 'Keine Kurse entsprechen den aktuellen Filtern.'
          : 'Keine Kurse in der Vorbereitung gefunden.'
      "
    />
    <UButton
      v-if="activeFilters.length"
      color="neutral"
      variant="outline"
      size="sm"
      class="min-h-11 lg:min-h-9 rounded-full"
      @click="resetFilters"
    >
      Filter zurücksetzen
    </UButton>
  </div>
  <ReadinessCardsGrid
    v-else
    :rows="rows"
    :selection-mode="selectionMode"
    :selected-ids="selectedIds"
    @shift-pointerdown="setNextShiftKey"
    @toggle-select="toggleSelect"
  />
</template>
