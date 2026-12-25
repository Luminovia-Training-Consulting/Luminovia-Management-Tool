<script setup lang="ts">
import SearchField from '~/components/atoms/SearchField.vue'
import ActiveFilterChips, { type ActiveFilterChip } from '~/components/molecules/ActiveFilterChips.vue'
import type { SupportBulkMode, SupportInboxSort } from '~/composables/support/useSupportInbox'
import { fromSelectValue, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

interface SummaryPill {
  readonly value: string
  readonly label: string
  readonly count: number | undefined
}

defineProps<{
  staff: boolean
  summaryPills: readonly SummaryPill[]
  search: string
  status: string
  categoryFilter: string
  priorityFilter: string
  assigneeFilter: string
  sortBy: SupportInboxSort
  filterOpen: boolean
  popoverFilterCount: number
  filtered: boolean
  activeFilterChips: readonly ActiveFilterChip[]
  statusFilterItems: readonly PortalSelectItem[]
  categoryFilterItems: readonly PortalSelectItem[]
  priorityFilterItems: readonly PortalSelectItem[]
  assigneeFilterItems: readonly PortalSelectItem[]
  sortFilterItems: readonly PortalSelectItem[]
  visibleCount: number
  selectedCount: number
  allSelected: boolean
  canBulkManage: boolean
  eligibleReopenCount: number
  busy: boolean
  bulkBusy: boolean
}>()

const emit = defineEmits<{
  'update:search': [value: string]
  'update:status': [value: string]
  'update:categoryFilter': [value: string]
  'update:priorityFilter': [value: string]
  'update:assigneeFilter': [value: string]
  'update:sortBy': [value: SupportInboxSort]
  'update:filterOpen': [value: boolean]
  apply: []
  reset: []
  removeChip: [key: string]
  exportCsv: []
  exportJson: []
  refresh: []
  selectAll: []
  clearSelection: []
  openBulk: [mode: SupportBulkMode]
}>()
</script>

<template>
  <UCard :class="portalCardClass({ accent: 'pink' })" :ui="{ body: 'grid gap-2.5 p-3 sm:p-4' }">
    <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Statusübersicht">
      <UButton
        v-for="pill in summaryPills"
        :key="pill.value || 'all'"
        type="button"
        size="sm"
        :color="status === pill.value ? 'primary' : 'neutral'"
        :variant="status === pill.value ? 'solid' : 'outline'"
        :aria-pressed="status === pill.value"
        class="min-h-0 h-7 rounded-full px-2.5 text-xs tabular-nums"
        @click="emit('update:status', pill.value)"
      >
        {{ pill.label }}<template v-if="pill.count !== undefined">: {{ pill.count }}</template>
      </UButton>
    </div>
    <form
      class="flex flex-wrap items-center gap-2"
      role="search"
      aria-label="Tickets filtern"
      @submit.prevent="emit('apply')"
    >
      <SearchField
        :model-value="search"
        class="min-w-44 flex-1"
        label="Tickets suchen"
        maxlength="200"
        placeholder="Tickets suchen"
        @update:model-value="emit('update:search', String($event ?? ''))"
      />
      <UPopover
        :open="filterOpen"
        :content="{ align: 'end', side: 'bottom', sideOffset: 6 }"
        :ui="{ content: 'w-80 max-w-[calc(100vw-2rem)] p-4' }"
        @update:open="emit('update:filterOpen', $event)"
      >
        <UButton
          type="button"
          :color="popoverFilterCount > 0 ? 'primary' : 'neutral'"
          :variant="popoverFilterCount > 0 ? 'soft' : 'outline'"
          size="sm"
          icon="i-lucide-sliders-horizontal"
          class="shrink-0 gap-1.5 rounded-full"
          :aria-expanded="filterOpen"
        >
          Filter
          <UBadge
            v-if="popoverFilterCount > 0"
            color="info"
            variant="subtle"
            class="ml-0.5 px-1.5 py-0 text-[0.65rem] tabular-nums"
          >
            {{ popoverFilterCount }}
          </UBadge>
        </UButton>
        <template #content>
          <div class="grid gap-3">
            <div class="flex items-center justify-between">
              <p class="text-sm font-semibold">Filter &amp; Sortierung</p>
              <UButton
                v-if="filtered"
                type="button"
                color="neutral"
                variant="ghost"
                size="sm"
                class="min-h-0 h-auto px-2 py-1 text-xs"
                @click="emit('reset')"
              >
                Zurücksetzen
              </UButton>
            </div>
            <label class="grid gap-1 text-xs font-medium text-muted">
              Status
              <USelect
                :model-value="toSelectValue(status)"
                :items="[...statusFilterItems]"
                value-key="value"
                label-key="label"
                aria-label="Status"
                class="w-full"
                @update:model-value="emit('update:status', fromSelectValue($event))"
              />
            </label>
            <label class="grid gap-1 text-xs font-medium text-muted">
              Kategorie
              <USelect
                :model-value="toSelectValue(categoryFilter)"
                :items="[...categoryFilterItems]"
                value-key="value"
                label-key="label"
                aria-label="Kategorie filtern"
                class="w-full"
                @update:model-value="emit('update:categoryFilter', fromSelectValue($event))"
              />
            </label>
            <label class="grid gap-1 text-xs font-medium text-muted">
              Priorität
              <USelect
                :model-value="toSelectValue(priorityFilter)"
                :items="[...priorityFilterItems]"
                value-key="value"
                label-key="label"
                aria-label="Priorität filtern"
                class="w-full"
                @update:model-value="emit('update:priorityFilter', fromSelectValue($event))"
              />
            </label>
            <label v-if="staff" class="grid gap-1 text-xs font-medium text-muted">
              Zuständige Person
              <USelect
                :model-value="toSelectValue(assigneeFilter)"
                :items="[...assigneeFilterItems]"
                value-key="value"
                label-key="label"
                aria-label="Zuweisung filtern"
                class="w-full"
                @update:model-value="emit('update:assigneeFilter', fromSelectValue($event))"
              />
            </label>
            <label class="grid gap-1 text-xs font-medium text-muted">
              Sortierung
              <USelect
                :model-value="sortBy"
                :items="[...sortFilterItems]"
                value-key="value"
                label-key="label"
                aria-label="Sortierung"
                class="w-full"
                @update:model-value="emit('update:sortBy', String($event ?? 'updated') as SupportInboxSort)"
              />
            </label>
          </div>
        </template>
      </UPopover>
      <UButton
        v-if="visibleCount"
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="bulkBusy"
        @click="emit('exportCsv')"
      >
        {{ selectedCount ? `CSV (${selectedCount})` : 'CSV' }}
      </UButton>
      <UButton
        v-if="visibleCount"
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="bulkBusy"
        @click="emit('exportJson')"
      >
        {{ selectedCount ? `JSON (${selectedCount})` : 'JSON' }}
      </UButton>
      <UButton
        type="button"
        color="primary"
        variant="soft"
        size="sm"
        square
        icon="i-lucide-refresh-cw"
        class="rounded-full"
        aria-label="Tickets aktualisieren"
        :disabled="busy || bulkBusy"
        @click="emit('refresh')"
      />
    </form>
    <ActiveFilterChips
      :chips="[...activeFilterChips]"
      @remove="emit('removeChip', $event)"
      @reset="emit('reset')"
    />
    <div v-if="canBulkManage && visibleCount" class="flex flex-wrap items-center gap-2 pt-0.5">
      <UButton
        v-if="!allSelected"
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="bulkBusy"
        @click="emit('selectAll')"
        >Alle auswählen</UButton
      >
      <template v-if="selectedCount">
        <span class="text-xs font-medium text-muted tabular-nums">{{ selectedCount }} ausgewählt</span>
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="bulkBusy"
          @click="emit('openBulk', 'status')"
          >Status ändern</UButton
        >
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="bulkBusy"
          @click="emit('openBulk', 'priority')"
          >Priorität ändern</UButton
        >
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="bulkBusy"
          @click="emit('openBulk', 'assign')"
          >Zuweisen</UButton
        >
        <UButton
          v-if="eligibleReopenCount"
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="bulkBusy"
          @click="emit('openBulk', 'reopen')"
          >Erneut öffnen</UButton
        >
        <UButton
          type="button"
          color="error"
          variant="solid"
          size="sm"
          class="rounded-full"
          :disabled="bulkBusy"
          @click="emit('openBulk', 'delete')"
          >Löschen</UButton
        >
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          class="rounded-full"
          :disabled="bulkBusy"
          @click="emit('clearSelection')"
          >Auswahl leeren</UButton
        >
      </template>
    </div>
  </UCard>
</template>
