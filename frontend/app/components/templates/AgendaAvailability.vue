<script setup lang="ts">
import AgendaAvailabilityForm from '~/components/organisms/AgendaAvailabilityForm.vue'
import AgendaAvailabilityMyEntries from '~/components/organisms/AgendaAvailabilityMyEntries.vue'
import AgendaAvailabilityTeamPanel from '~/components/organisms/AgendaAvailabilityTeamPanel.vue'
import { formatHours, useAgendaAvailability } from '~/composables/agenda/useAgendaAvailability'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{ from: Date; to: Date; zone: string }>()
const emit = defineEmits<{ changed: [] }>()

const {
  canViewTeam,
  tabItems,
  activeTab,
  zoneItems,
  myEntries,
  myLoadState,
  myRefreshing,
  myNotice,
  myError,
  myBusy,
  mineSearch,
  mineKindFilter,
  mineVisibilityFilter,
  mineActiveFilters,
  confirmDeleteId,
  bulkSelectMode,
  selectedIds,
  bulkDeleteConfirm,
  form,
  isEditing,
  summary,
  sortedMyEntries,
  selectedUnshared,
  selectedShared,
  selectedAvailable,
  selectedUnavailable,
  toggleSelectEntry,
  selectAllEntries,
  clearSelectedEntries,
  bulkUpdateSelectedEntries,
  deleteSelectedEntries,
  exportMyCsv,
  clearMineFilter,
  resetMineFilters,
  startEdit,
  cancelEdit,
  loadMine,
  submitEntry,
  deleteEntry,
  teamEntries,
  teamLoadState,
  teamRefreshing,
  teamError,
  teamSearch,
  teamKindFilter,
  teamActiveFilters,
  teamFromDate,
  teamToDate,
  teamRangeInvalid,
  teamWindowClamped,
  teamWindowTo,
  groupedTeam,
  teamSummary,
  clearTeamFilter,
  resetTeamFilters,
  loadTeam,
  exportTeamCsv,
} = useAgendaAvailability({
  getFrom: () => props.from,
  getTo: () => props.to,
  getZone: () => props.zone,
  onChanged: () => emit('changed'),
})
</script>

<template>
  <UTabs
    v-model="activeTab"
    :items="tabItems"
    aria-label="Verfügbarkeiten"
    :ui="{
      root: 'min-w-0 gap-4',
      list: 'flex w-full gap-1.5 rounded-2xl border border-default bg-surface-muted/80 p-1.5',
      indicator: 'hidden',
      trigger:
        'min-h-9 flex-1 rounded-xl px-3 text-xs data-[state=active]:bg-primary data-[state=active]:text-primary-foreground data-[state=active]:shadow-sm',
      content: 'min-w-0',
    }"
  >
    <template #mine>
      <div class="grid gap-4 text-sm">
        <div class="grid gap-3 sm:grid-cols-2">
          <UCard
            :class="portalCardClass({ surface: 'tile', accent: 'mint' })"
            :ui="{ body: 'grid gap-1 p-4' }"
          >
            <span class="text-xs font-medium text-muted-foreground">Verfügbar</span>
            <p class="text-xl font-semibold tabular-nums">{{ summary.availableCount }} Einträge</p>
            <p class="text-xs text-muted-foreground tabular-nums">
              {{ formatHours(summary.availableHours) }}
            </p>
          </UCard>
          <UCard
            :class="portalCardClass({ surface: 'tile', accent: 'pink' })"
            :ui="{ body: 'grid gap-1 p-4' }"
          >
            <span class="text-xs font-medium text-muted-foreground">Blockiert</span>
            <p class="text-xl font-semibold tabular-nums">{{ summary.unavailableCount }} Einträge</p>
            <p class="text-xs text-muted-foreground tabular-nums">
              {{ formatHours(summary.unavailableHours) }}
            </p>
          </UCard>
        </div>

        <UAlert v-if="myNotice" color="success" variant="subtle" role="status" :description="myNotice" />
        <UAlert v-if="myError" color="error" variant="subtle" role="alert">
          <template #description>
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span>{{ myError }}</span>
              <UButton
                type="button"
                color="neutral"
                variant="outline"
                size="sm"
                class="rounded-full"
                @click="loadMine(true)"
                >Neu laden</UButton
              >
            </div>
          </template>
        </UAlert>

        <AgendaAvailabilityForm
          :form="form"
          :zone-items="zoneItems"
          :is-editing="isEditing"
          :busy="myBusy"
          @submit="submitEntry"
          @cancel="cancelEdit"
          @update:kind="form.kind = $event"
          @update:time-zone="form.time_zone = $event"
          @update:starts-at="form.starts_at = $event"
          @update:ends-at="form.ends_at = $event"
          @update:notes="form.notes = $event"
          @update:share-with-management="form.share_with_management = $event"
        />

        <AgendaAvailabilityMyEntries
          :entries="sortedMyEntries"
          :total-count="myEntries.length"
          :zone="props.zone"
          :load-state="myLoadState"
          :refreshing="myRefreshing"
          :busy="myBusy"
          :search="mineSearch"
          :kind-filter="mineKindFilter"
          :visibility-filter="mineVisibilityFilter"
          :active-filters="mineActiveFilters"
          :confirm-delete-id="confirmDeleteId"
          :bulk-select-mode="bulkSelectMode"
          :selected-ids="selectedIds"
          :selected-unshared-count="selectedUnshared.length"
          :selected-shared-count="selectedShared.length"
          :selected-available-count="selectedAvailable.length"
          :selected-unavailable-count="selectedUnavailable.length"
          :bulk-delete-confirm="bulkDeleteConfirm"
          @reload="loadMine(true)"
          @export-csv="exportMyCsv"
          @toggle-bulk-mode="bulkSelectMode = !bulkSelectMode"
          @update:search="mineSearch = $event"
          @update:kind-filter="mineKindFilter = $event"
          @update:visibility-filter="mineVisibilityFilter = $event"
          @clear-filter="clearMineFilter"
          @reset-filters="resetMineFilters"
          @toggle-select="toggleSelectEntry"
          @select-all="selectAllEntries"
          @bulk-share="
            bulkUpdateSelectedEntries(
              { share_with_management: $event },
              $event ? 'freigegeben' : 'auf privat gesetzt',
            )
          "
          @bulk-kind="
            bulkUpdateSelectedEntries(
              { kind: $event },
              $event === 'available' ? 'auf verfügbar gesetzt' : 'auf blockiert gesetzt',
            )
          "
          @request-bulk-delete="bulkDeleteConfirm = true"
          @confirm-bulk-delete="deleteSelectedEntries"
          @cancel-bulk-delete="bulkDeleteConfirm = false"
          @clear-selection="clearSelectedEntries"
          @edit="startEdit"
          @request-delete="confirmDeleteId = $event"
          @confirm-delete="deleteEntry"
          @cancel-delete="confirmDeleteId = ''"
        />
      </div>
    </template>

    <template v-if="canViewTeam" #team>
      <AgendaAvailabilityTeamPanel
        :entries-count="teamEntries.length"
        :summary="teamSummary"
        :refreshing="teamRefreshing"
        :window-clamped="teamWindowClamped"
        :window-to="teamWindowTo"
        :zone="props.zone"
        :error="teamError"
        :from-date="teamFromDate"
        :to-date="teamToDate"
        :range-invalid="teamRangeInvalid"
        :search="teamSearch"
        :kind-filter="teamKindFilter"
        :active-filters="teamActiveFilters"
        :load-state="teamLoadState"
        :groups="groupedTeam"
        @reload="loadTeam(true)"
        @update:from-date="teamFromDate = $event"
        @update:to-date="teamToDate = $event"
        @update:search="teamSearch = $event"
        @update:kind-filter="teamKindFilter = $event"
        @clear-filter="clearTeamFilter"
        @reset-filters="resetTeamFilters"
        @export-csv="exportTeamCsv"
      />
    </template>
  </UTabs>
</template>
