<script setup lang="ts">
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { WaitlistEntry } from '~/lib/job-insights'
import type { JobError } from '~/lib/jobs'
import { portalCardClass, toneAt } from '~/lib/tones'

type WaitlistFilter = 'all' | 'available' | 'can-join'
type WaitlistSort = 'joined-desc' | 'joined-asc' | 'title-asc' | 'title-desc'

const waitlistSortItems: Array<{ label: string; value: WaitlistSort }> = [
  { label: 'Zuletzt beigetreten', value: 'joined-desc' },
  { label: 'Älteste zuerst', value: 'joined-asc' },
  { label: 'Titel (A–Z)', value: 'title-asc' },
  { label: 'Titel (Z–A)', value: 'title-desc' },
]

const waitlistFilterPills: ReadonlyArray<{ key: WaitlistFilter; label: string }> = [
  { key: 'all', label: 'Alle' },
  { key: 'available', label: 'Verfügbar' },
  { key: 'can-join', label: 'Anmeldung offen' },
]

defineProps<{
  entries: WaitlistEntry[]
  filteredEntries: WaitlistEntry[]
  selectedEntries: WaitlistEntry[]
  selectedIds: ReadonlySet<string>
  loaded: boolean
  loading: boolean
  error?: JobError
  busyId: string
  bulkBusy: boolean
  hasActiveFilters: boolean
  formatStart: (value: string, timeZone?: string) => string
}>()

const search = defineModel<string>('search', { required: true })
const filter = defineModel<WaitlistFilter>('filter', { required: true })
const sort = defineModel<WaitlistSort>('sort', { required: true })

const emit = defineEmits<{
  select: [id: string]
  exportCsv: [onlySelected: boolean]
  refresh: []
  resetFilters: []
  setSelection: [jobId: string, selected: boolean]
  selectAll: []
  clearSelection: []
  bulkLeave: []
  leave: [entry: WaitlistEntry]
}>()

function onSortChange(next: unknown) {
  if (next === 'joined-desc' || next === 'joined-asc' || next === 'title-asc' || next === 'title-desc') {
    sort.value = next
  }
}
</script>

<template>
  <div class="grid min-w-0 gap-3 pt-1">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <p class="text-sm text-muted-foreground">
        Deine bestehenden Wartelisteneinträge. Du kannst den jeweiligen Auftrag öffnen oder dich abmelden.
      </p>
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          v-if="filteredEntries.length"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          @click="emit('exportCsv', false)"
        >
          CSV-Export
        </UButton>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="loading || bulkBusy"
          @click="emit('refresh')"
        >
          Aktualisieren
        </UButton>
      </div>
    </div>

    <template v-if="entries.length">
      <div class="grid min-w-0 gap-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-center">
        <SearchField v-model="search" label="Warteliste durchsuchen" placeholder="Auftrag suchen …" />
        <USelect
          :model-value="sort"
          :items="waitlistSortItems"
          value-key="value"
          label-key="label"
          class="w-full sm:w-auto sm:min-w-44"
          aria-label="Warteliste sortieren"
          @update:model-value="onSortChange"
        />
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          v-for="pill in waitlistFilterPills"
          :key="pill.key"
          type="button"
          :color="filter === pill.key ? 'primary' : 'neutral'"
          :variant="filter === pill.key ? 'solid' : 'outline'"
          size="sm"
          class="h-7 rounded-full px-3 text-xs"
          @click="filter = pill.key"
        >
          {{ pill.label }}
        </UButton>
        <UButton
          v-if="hasActiveFilters"
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          trailing-icon="i-lucide-x"
          class="h-7 gap-1 rounded-full px-2.5 text-xs"
          @click="emit('resetFilters')"
        >
          Filter zurücksetzen
        </UButton>
      </div>
      <div
        v-if="filteredEntries.length"
        class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-hairline/80 bg-surface-muted/40 px-3 py-2 text-xs"
      >
        <span class="font-medium tabular-nums">{{ selectedEntries.length }} ausgewählt</span>
        <div class="flex flex-wrap items-center gap-2">
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            :disabled="bulkBusy"
            @click="emit('selectAll')"
          >
            Alle auswählen
          </UButton>
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-download"
            :disabled="bulkBusy || !selectedEntries.length"
            @click="emit('exportCsv', true)"
          >
            Auswahl CSV ({{ selectedEntries.length }})
          </UButton>
          <UButton
            color="error"
            variant="solid"
            size="sm"
            icon="i-lucide-trash-2"
            :disabled="bulkBusy || !selectedEntries.length"
            @click="emit('bulkLeave')"
          >
            Auswahl abmelden ({{ selectedEntries.length }})
          </UButton>
          <UButton
            color="neutral"
            variant="ghost"
            size="sm"
            :disabled="bulkBusy || !selectedEntries.length"
            @click="emit('clearSelection')"
          >
            Auswahl leeren
          </UButton>
        </div>
      </div>
    </template>

    <AsyncState v-if="loading && !loaded" state="loading" />
    <AsyncState v-else-if="error" :state="error" @retry="emit('refresh')" />
    <UEmpty
      v-else-if="!entries.length"
      icon="i-lucide-clock"
      title="Keine Wartelisteneinträge"
      description="Aktuell stehst du für keinen Auftrag auf der Warteliste."
    />
    <UEmpty
      v-else-if="!filteredEntries.length"
      icon="i-lucide-clock"
      title="Keine passenden Einträge"
      description="Passe Suche oder Filter an."
    />
    <ul v-else class="grid min-w-0 gap-3">
      <li v-for="(entry, index) in filteredEntries" :key="entry.job_id">
        <UCard
          :class="[portalCardClass({ accent: toneAt(index) }), 'rounded-2xl']"
          :ui="{ body: 'grid gap-3 p-4 sm:p-4' }"
        >
          <div class="flex flex-wrap items-start justify-between gap-3">
            <div class="flex min-w-0 flex-1 items-start gap-2.5">
              <UCheckbox
                :model-value="selectedIds.has(entry.job_id)"
                :disabled="bulkBusy || busyId === entry.job_id"
                :aria-label="`Wartelisteneintrag auswählen: ${entry.title || 'Auftrag'}`"
                class="mt-1"
                @update:model-value="emit('setSelection', entry.job_id, $event === true)"
              />
              <div class="grid min-w-0 gap-1">
                <h3 class="font-display text-base font-semibold tracking-tight wrap-anywhere">
                  {{ entry.title || 'Auftrag (Titel ausgeblendet)' }}
                </h3>
                <span
                  v-if="entry.joined_at"
                  class="inline-flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground tabular-nums"
                >
                  <UIcon name="i-lucide-clock" class="size-3.5 shrink-0" aria-hidden="true" />
                  Beigetreten: {{ formatStart(entry.joined_at) }}
                </span>
              </div>
            </div>
            <div class="flex shrink-0 flex-wrap items-center gap-2">
              <UButton
                color="primary"
                variant="solid"
                size="sm"
                trailing-icon="i-lucide-arrow-up-right"
                class="rounded-full"
                @click="emit('select', entry.job_id)"
              >
                Auftrag öffnen
              </UButton>
              <UButton
                color="neutral"
                variant="outline"
                size="sm"
                icon="i-lucide-trash-2"
                class="rounded-full"
                :disabled="bulkBusy || busyId === entry.job_id"
                @click="emit('leave', entry)"
              >
                Abmelden
              </UButton>
            </div>
          </div>
        </UCard>
      </li>
    </ul>
  </div>
</template>
