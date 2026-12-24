<script setup lang="ts">
import { computed } from 'vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { AvailabilityKind, SharedAvailabilityEntry } from '~/lib/availability'
import { formatDateTimeDe } from '~/lib/format-cache'
import { selectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

type TeamFilterKey = 'search' | 'kind'

export interface TeamAvailabilityGroup {
  userId: string
  displayName: string
  entries: SharedAvailabilityEntry[]
}

export interface TeamAvailabilitySummary {
  lecturers: number
  available: number
  unavailable: number
}

const props = defineProps<{
  entriesCount: number
  summary: TeamAvailabilitySummary
  refreshing: boolean
  windowClamped: boolean
  windowTo: Date
  zone: string
  error: string
  fromDate: string
  toDate: string
  rangeInvalid: boolean
  search: string
  kindFilter: 'all' | AvailabilityKind
  activeFilters: ReadonlyArray<{ key: TeamFilterKey; label: string }>
  loadState: 'loading' | 'ready' | 'empty' | 'denied' | 'unavailable'
  groups: ReadonlyArray<TeamAvailabilityGroup>
}>()

const emit = defineEmits<{
  reload: []
  'update:from-date': [value: string]
  'update:to-date': [value: string]
  'update:search': [value: string]
  'update:kind-filter': [value: 'all' | AvailabilityKind]
  'clear-filter': [key: TeamFilterKey]
  'reset-filters': []
  'export-csv': []
}>()

const teamKindFilterItems = [
  selectItem('Alle Status', 'all'),
  selectItem('Nur Verfügbar', 'available'),
  selectItem('Nur Blockiert', 'unavailable'),
]

const fromDateModel = computed<string>({
  get: () => props.fromDate,
  set: (value) => emit('update:from-date', value),
})
const toDateModel = computed<string>({
  get: () => props.toDate,
  set: (value) => emit('update:to-date', value),
})
const searchModel = computed<string>({
  get: () => props.search,
  set: (value) => emit('update:search', value),
})
const kindModel = computed<string>({
  get: () => props.kindFilter,
  set: (value) =>
    emit('update:kind-filter', value === 'available' || value === 'unavailable' ? value : 'all'),
})
</script>

<template>
  <div class="grid gap-4 text-sm">
    <div v-if="entriesCount" class="flex flex-wrap items-center gap-2">
      <UBadge color="neutral" variant="soft">Dozenten: {{ summary.lecturers }}</UBadge>
      <UBadge color="success" variant="subtle">Verfügbar: {{ summary.available }}</UBadge>
      <UBadge color="error" variant="subtle">Blockiert: {{ summary.unavailable }}</UBadge>
      <UBadge v-if="refreshing" color="neutral" variant="soft" role="status">Wird aktualisiert …</UBadge>
    </div>

    <UAlert
      v-if="windowClamped"
      color="info"
      variant="subtle"
      role="status"
      :description="`Die Team-Übersicht ist auf maximal 90 Tage ab dem Startdatum begrenzt (bis ${formatDateTimeDe(windowTo, zone)}).`"
    />

    <UAlert v-if="error" color="error" variant="subtle" role="alert">
      <template #description>
        <div class="flex flex-wrap items-center justify-between gap-2">
          <span>{{ error }}</span>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            class="rounded-full"
            @click="emit('reload')"
            >Neu laden</UButton
          >
        </div>
      </template>
    </UAlert>

    <div class="grid gap-3 sm:grid-cols-[1fr_1fr_auto] sm:items-end">
      <FieldLabel label="Team Von">
        <UInput v-model="fromDateModel" type="date" :aria-invalid="rangeInvalid" class="w-full" />
      </FieldLabel>
      <FieldLabel label="Team Bis">
        <UInput v-model="toDateModel" type="date" :aria-invalid="rangeInvalid" class="w-full" />
      </FieldLabel>
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="rangeInvalid"
        @click="emit('reload')"
      >
        Zeitraum laden
      </UButton>
    </div>

    <div class="grid gap-3 sm:grid-cols-2">
      <FieldLabel label="Dozent filtern">
        <SearchField v-model="searchModel" label="Nach Dozent suchen" placeholder="Name eingeben…" />
      </FieldLabel>

      <FieldLabel label="Status">
        <USelect
          v-model="kindModel"
          :items="teamKindFilterItems"
          value-key="value"
          label-key="label"
          class="w-full"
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

    <div class="flex flex-wrap justify-end gap-2">
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-download"
        class="rounded-full"
        :disabled="!groups.length"
        @click="emit('export-csv')"
      >
        CSV-Export
      </UButton>
    </div>

    <AsyncState v-if="loadState !== 'ready'" :state="loadState" @retry="emit('reload')" />

    <AsyncState
      v-else-if="!groups.length"
      state="empty"
      message="Keine passenden freigegebenen Einträge gefunden."
    />

    <div v-else class="grid gap-3">
      <UCard
        v-for="group in groups"
        :key="group.userId"
        :class="portalCardClass()"
        :ui="{ body: 'grid gap-3 p-4' }"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h3 class="font-semibold">{{ group.displayName }}</h3>
          <UBadge color="neutral" variant="soft">{{ group.entries.length }} Einträge</UBadge>
        </div>

        <div class="grid gap-2">
          <div
            v-for="entry in group.entries"
            :key="entry.id"
            class="flex flex-wrap items-center justify-between gap-2 border-t border-hairline pt-2"
          >
            <div class="flex flex-wrap items-center gap-2">
              <UBadge :color="entry.kind === 'available' ? 'success' : 'error'" variant="subtle">
                {{ entry.kind === 'available' ? 'Verfügbar' : 'Blockiert' }}
              </UBadge>
              <span class="tabular-nums">
                {{ formatDateTimeDe(entry.starts_at, zone) }} –
                {{ formatDateTimeDe(entry.ends_at, zone) }}
              </span>
            </div>
            <span class="text-xs text-muted-foreground">{{ entry.time_zone }}</span>
          </div>
        </div>
      </UCard>
    </div>
  </div>
</template>
