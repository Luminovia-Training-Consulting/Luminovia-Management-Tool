<script setup lang="ts">
import type { Offer } from '~/lib/job-board'
import type { PortalSelectItem } from '~/lib/select-items'

type CapacityFilter = 'all' | 'open' | 'full' | 'empty'
type BoardSort = 'newest' | 'oldest' | 'title-asc' | 'title-desc' | 'capacity' | 'confirmed'
type BoardFilterKey = 'query' | 'lecturer' | 'status' | 'capacity'

defineProps<{
  hasLecturers: boolean
  lecturerFilterItems: PortalSelectItem[]
  statusFilterItems: Array<{ label: string; value: 'all' | Offer['status'] }>
  capacityFilterItems: Array<{ label: string; value: CapacityFilter }>
  sortItems: Array<{ label: string; value: BoardSort }>
  activeFilters: Array<{ key: BoardFilterKey; label: string }>
  refreshing: boolean
  paginated: boolean
  loadedCount: number
  hasMore: boolean
}>()

const selectedLecturer = defineModel<string>('selectedLecturer', { required: true })
const statusFilter = defineModel<'all' | Offer['status']>('statusFilter', { required: true })
const capacityFilter = defineModel<CapacityFilter>('capacityFilter', { required: true })
const sortBy = defineModel<BoardSort>('sortBy', { required: true })

const emit = defineEmits<{
  clearFilter: [key: BoardFilterKey]
  resetFilters: []
}>()
</script>
<template>
  <div class="grid min-w-0 gap-3">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="sm:hidden">
        <UPopover :content="{ align: 'start', sideOffset: 8 }" :ui="{ content: 'w-72 p-3' }">
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-sliders-horizontal"
            class="rounded-full"
          >
            Filter &amp; Sortierung
            <UBadge
              v-if="activeFilters.length"
              color="neutral"
              variant="soft"
              size="xs"
              :label="activeFilters.length"
              class="px-1.5 py-0"
            />
          </UButton>
          <template #content>
            <div class="grid gap-2.5">
              <label v-if="hasLecturers" class="grid gap-1 text-xs font-medium text-muted">
                Dozent
                <USelect
                  v-model="selectedLecturer"
                  :items="lecturerFilterItems"
                  value-key="value"
                  label-key="label"
                  aria-label="Dozent filtern (mobil)"
                  class="w-full"
                />
              </label>
              <label class="grid gap-1 text-xs font-medium text-muted">
                Spalte
                <USelect
                  v-model="statusFilter"
                  :items="statusFilterItems"
                  value-key="value"
                  label-key="label"
                  aria-label="Spalte filtern (mobil)"
                  class="w-full"
                />
              </label>
              <label class="grid gap-1 text-xs font-medium text-muted">
                Auslastung
                <USelect
                  v-model="capacityFilter"
                  :items="capacityFilterItems"
                  value-key="value"
                  label-key="label"
                  aria-label="Auslastung filtern (mobil)"
                  class="w-full"
                />
              </label>
              <label class="grid gap-1 text-xs font-medium text-muted">
                Sortierung
                <USelect
                  v-model="sortBy"
                  :items="sortItems"
                  value-key="value"
                  label-key="label"
                  aria-label="Sortierung (mobil)"
                  class="w-full"
                />
              </label>
            </div>
          </template>
        </UPopover>
      </div>
      <div class="hidden min-w-0 flex-wrap items-center gap-2 sm:flex">
        <USelect
          v-if="hasLecturers"
          v-model="selectedLecturer"
          :items="lecturerFilterItems"
          value-key="value"
          label-key="label"
          class="w-auto min-w-40 max-w-full sm:max-w-56"
          aria-label="Dozent filtern"
        />
        <USelect
          v-model="statusFilter"
          :items="statusFilterItems"
          value-key="value"
          label-key="label"
          class="w-auto min-w-40 max-w-full sm:max-w-56"
          aria-label="Spalte filtern"
        />
        <USelect
          v-model="capacityFilter"
          :items="capacityFilterItems"
          value-key="value"
          label-key="label"
          class="w-auto min-w-40 max-w-full sm:max-w-56"
          aria-label="Auslastung filtern"
        />
        <USelect
          v-model="sortBy"
          :items="sortItems"
          value-key="value"
          label-key="label"
          class="w-auto min-w-40 max-w-full sm:max-w-56"
          aria-label="Sortierung"
        />
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <UBadge v-if="refreshing" color="neutral" variant="soft" role="status" label="Wird aktualisiert …" />
        <UBadge
          v-if="paginated"
          as="span"
          color="neutral"
          variant="soft"
          class="rounded-full bg-default/80 px-3 py-1.5 text-xs font-semibold tabular-nums text-muted ring-1 ring-hairline/80"
          aria-live="polite"
        >
          {{ loadedCount }} Aufträge geladen{{ hasMore ? ' · weitere beim Scrollen' : '' }}
        </UBadge>
      </div>
    </div>
    <div v-if="activeFilters.length" class="flex flex-wrap items-center gap-2">
      <UButton
        v-for="pill in activeFilters"
        :key="pill.key"
        type="button"
        color="neutral"
        variant="outline"
        size="xs"
        trailing-icon="i-lucide-x"
        class="h-7 min-h-7 rounded-full px-2.5 text-xs"
        :label="pill.label"
        @click="emit('clearFilter', pill.key)"
      />
      <UButton
        type="button"
        color="neutral"
        variant="ghost"
        size="xs"
        class="h-7 min-h-7 rounded-full px-2.5 text-xs"
        label="Filter zurücksetzen"
        @click="emit('resetFilters')"
      />
    </div>
  </div>
</template>
