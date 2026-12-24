<script setup lang="ts">
import { computed } from 'vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AgendaAvailabilityBulkBar from '~/components/organisms/AgendaAvailabilityBulkBar.vue'
import type { AvailabilityEntry, AvailabilityKind } from '~/lib/availability'
import { formatDateTimeDe } from '~/lib/format-cache'
import { selectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

type MineFilterKey = 'search' | 'kind' | 'visibility'

const props = defineProps<{
  entries: AvailabilityEntry[]
  totalCount: number
  zone: string
  loadState: 'loading' | 'ready' | 'empty' | 'denied' | 'unavailable'
  refreshing: boolean
  busy: boolean
  search: string
  kindFilter: 'all' | AvailabilityKind
  visibilityFilter: 'all' | 'shared' | 'private'
  activeFilters: ReadonlyArray<{ key: MineFilterKey; label: string }>
  confirmDeleteId: string
  bulkSelectMode: boolean
  selectedIds: ReadonlySet<string>
  selectedUnsharedCount: number
  selectedSharedCount: number
  selectedAvailableCount: number
  selectedUnavailableCount: number
  bulkDeleteConfirm: boolean
}>()

const emit = defineEmits<{
  reload: []
  'export-csv': [onlySelected: boolean]
  'toggle-bulk-mode': []
  'update:search': [value: string]
  'update:kind-filter': [value: 'all' | AvailabilityKind]
  'update:visibility-filter': [value: 'all' | 'shared' | 'private']
  'clear-filter': [key: MineFilterKey]
  'reset-filters': []
  'toggle-select': [id: string]
  'select-all': []
  'bulk-share': [share: boolean]
  'bulk-kind': [kind: AvailabilityKind]
  'request-bulk-delete': []
  'confirm-bulk-delete': []
  'cancel-bulk-delete': []
  'clear-selection': []
  edit: [entry: AvailabilityEntry]
  'request-delete': [id: string]
  'confirm-delete': [entry: AvailabilityEntry]
  'cancel-delete': []
}>()

const kindFilterItems = [
  selectItem('Alle Arten', 'all'),
  selectItem('Verfügbar', 'available'),
  selectItem('Blockiert', 'unavailable'),
]
const visibilityFilterItems = [
  selectItem('Alle', 'all'),
  selectItem('Freigegeben', 'shared'),
  selectItem('Privat', 'private'),
]

const searchModel = computed<string>({
  get: () => props.search,
  set: (value) => emit('update:search', value),
})
const kindModel = computed<string>({
  get: () => props.kindFilter,
  set: (value) =>
    emit('update:kind-filter', value === 'available' || value === 'unavailable' ? value : 'all'),
})
const visibilityModel = computed<string>({
  get: () => props.visibilityFilter,
  set: (value) => emit('update:visibility-filter', value === 'shared' || value === 'private' ? value : 'all'),
})
</script>

<template>
  <section class="grid gap-3" aria-label="Eigene Einträge">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex flex-wrap items-center gap-2">
        <h3 class="font-semibold">Einträge im Zeitraum</h3>
        <UBadge v-if="refreshing" color="neutral" variant="soft" role="status">Wird aktualisiert …</UBadge>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          v-if="entries.length"
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="busy"
          @click="emit('export-csv', false)"
        >
          CSV-Export
        </UButton>
        <UButton
          v-if="bulkSelectMode || totalCount"
          type="button"
          :color="bulkSelectMode ? 'primary' : 'neutral'"
          :variant="bulkSelectMode ? 'solid' : 'outline'"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          :aria-pressed="bulkSelectMode"
          @click="emit('toggle-bulk-mode')"
        >
          Mehrfachauswahl
        </UButton>
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="emit('reload')"
        >
          Aktualisieren
        </UButton>
      </div>
    </div>

    <div v-if="totalCount" class="grid gap-3 sm:grid-cols-[minmax(0,1fr)_auto_auto] sm:items-end">
      <FieldLabel label="Eigene Einträge durchsuchen">
        <SearchField
          v-model="searchModel"
          label="Notiz oder Zeitzone suchen"
          placeholder="Notiz oder Zeitzone…"
        />
      </FieldLabel>
      <FieldLabel label="Art">
        <USelect v-model="kindModel" :items="kindFilterItems" value-key="value" label-key="label" />
      </FieldLabel>
      <FieldLabel label="Sichtbarkeit">
        <USelect
          v-model="visibilityModel"
          :items="visibilityFilterItems"
          value-key="value"
          label-key="label"
        />
      </FieldLabel>
    </div>

    <div v-if="activeFilters.length" class="flex flex-wrap items-center gap-2">
      <UButton
        v-for="pill in activeFilters"
        :key="pill.key"
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        trailing-icon="i-lucide-x"
        class="h-7 min-h-0 rounded-full px-2.5 text-xs"
        @click="emit('clear-filter', pill.key)"
      >
        {{ pill.label }}
      </UButton>
      <UButton
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        class="h-7 min-h-0 rounded-full px-2.5 text-xs"
        @click="emit('reset-filters')"
      >
        Filter zurücksetzen
      </UButton>
    </div>

    <AgendaAvailabilityBulkBar
      v-if="bulkSelectMode && entries.length"
      :selected-count="selectedIds.size"
      :unshared-count="selectedUnsharedCount"
      :shared-count="selectedSharedCount"
      :available-count="selectedAvailableCount"
      :unavailable-count="selectedUnavailableCount"
      :busy="busy"
      :confirm-delete="bulkDeleteConfirm"
      @select-all="emit('select-all')"
      @bulk-share="emit('bulk-share', $event)"
      @bulk-kind="emit('bulk-kind', $event)"
      @export-selected="emit('export-csv', true)"
      @request-delete="emit('request-bulk-delete')"
      @confirm-delete="emit('confirm-bulk-delete')"
      @cancel-delete="emit('cancel-bulk-delete')"
      @clear-selection="emit('clear-selection')"
    />

    <AsyncState v-if="loadState !== 'ready'" :state="loadState" @retry="emit('reload')" />

    <AsyncState
      v-else-if="!entries.length"
      state="empty"
      message="Keine passenden eigenen Einträge gefunden."
    />

    <div v-else class="grid gap-3">
      <UCard
        v-for="entry in entries"
        :key="entry.id"
        :class="['list-row-virtual', portalCardClass()]"
        :ui="{ body: 'grid gap-2 p-4' }"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex flex-wrap items-center gap-2">
            <UCheckbox
              v-if="bulkSelectMode"
              :model-value="selectedIds.has(entry.id)"
              :disabled="busy"
              aria-label="Verfügbarkeit auswählen"
              class="min-h-6"
              @update:model-value="emit('toggle-select', entry.id)"
            />
            <UBadge :color="entry.kind === 'available' ? 'success' : 'error'" variant="subtle">
              {{ entry.kind === 'available' ? 'Verfügbar' : 'Blockiert' }}
            </UBadge>
            <UBadge :color="entry.share_with_management ? 'info' : 'neutral'" variant="subtle">
              {{ entry.share_with_management ? 'Freigegeben' : 'Privat' }}
            </UBadge>
          </div>
          <span class="text-xs text-muted-foreground">{{ entry.time_zone }}</span>
        </div>

        <p class="font-medium tabular-nums">
          {{ formatDateTimeDe(entry.starts_at, zone) }} –
          {{ formatDateTimeDe(entry.ends_at, zone) }}
        </p>

        <p v-if="entry.notes" class="whitespace-pre-wrap text-xs text-muted-foreground wrap-anywhere">
          {{ entry.notes }}
        </p>

        <div class="flex flex-wrap items-center gap-2 pt-1">
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            class="rounded-full"
            :disabled="busy"
            @click="emit('edit', entry)"
          >
            Bearbeiten
          </UButton>

          <template v-if="confirmDeleteId === entry.id">
            <UButton
              type="button"
              color="error"
              variant="solid"
              size="sm"
              class="rounded-full"
              :disabled="busy"
              @click="emit('confirm-delete', entry)"
            >
              Wirklich löschen
            </UButton>
            <UButton
              type="button"
              color="neutral"
              variant="ghost"
              size="sm"
              class="rounded-full"
              :disabled="busy"
              @click="emit('cancel-delete')"
            >
              Abbrechen
            </UButton>
          </template>
          <UButton
            v-else
            type="button"
            color="neutral"
            variant="ghost"
            size="sm"
            class="rounded-full"
            :disabled="busy"
            @click="emit('request-delete', entry.id)"
          >
            Löschen
          </UButton>
        </div>
      </UCard>
    </div>
  </section>
</template>
