<script setup lang="ts">
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import BulkSelectionBar from '~/components/molecules/BulkSelectionBar.vue'
import { timesheetStateColor, type TimesheetSortOrder } from '~/composables/finance/useFinanceTimesheets'
import { formatDateTimeDe } from '~/lib/format-cache'
import {
  formatTimesheetMinutes,
  timesheetStateLabels,
  timesheetStates,
  type Timesheet,
  type TimesheetAction,
  type TimesheetSession,
  type TimesheetState,
} from '~/lib/timesheets'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  actorId: string
  canReview: boolean
  loading: boolean
  busy: boolean
  editableSessions: readonly TimesheetSession[]
  sortedItems: readonly Timesheet[]
  filteredItems: readonly Timesheet[]
  selectedSet: ReadonlySet<string>
  selectedCount: number
  selectedDraftItems: readonly Timesheet[]
  selectedSubmittedItems: readonly Timesheet[]
  selectedApprovedItems: readonly Timesheet[]
  stateCounts: Record<TimesheetState, number>
  summaryMinutes: { net: number; pause: number; selected: boolean }
  search: string
  sortBy: TimesheetSortOrder
  sortItems: readonly { label: string; value: TimesheetSortOrder }[]
  stateFilter: '' | TimesheetState
}>()

const emit = defineEmits<{
  'update:search': [value: string]
  'update:sortBy': [value: TimesheetSortOrder]
  'update:stateFilter': [value: '' | TimesheetState]
  newEntry: [slot: TimesheetSession]
  editEntry: [item: Timesheet]
  toggleSelection: [id: string, checked: boolean]
  selectAll: []
  clearSelection: []
  manageBatch: [targets: readonly Timesheet[], action: TimesheetAction]
  openDecision: [targets: readonly Timesheet[], action: 'reject' | 'request_correction']
  openHistory: [item: Timesheet]
}>()
</script>

<template>
  <UCard
    v-if="editableSessions.length"
    :class="[portalCardClass({ accent: 'mint' }), 'rounded-2xl']"
    :ui="{ body: 'space-y-3 p-4' }"
  >
    <h3 class="font-display text-base font-semibold tracking-tight">
      Erfasste Termine ({{ editableSessions.length }})
    </h3>
    <ul class="divide-y divide-hairline/80">
      <li
        v-for="slot in editableSessions"
        :key="slot.id"
        class="list-row-virtual flex flex-wrap items-center justify-between gap-2 py-2.5 text-sm wrap-anywhere"
      >
        <div class="min-w-0">
          <strong class="font-medium">{{ slot.title }}</strong>
          <p class="text-xs text-muted tabular-nums">
            {{ formatDateTimeDe(slot.starts_at, slot.time_zone) }} –
            {{ formatDateTimeDe(slot.ends_at, slot.time_zone) }} · {{ slot.time_zone }}
          </p>
        </div>
        <UButton
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="emit('newEntry', slot)"
        >
          Erfassen
        </UButton>
      </li>
    </ul>
  </UCard>

  <UCard
    v-if="sortedItems.length"
    :class="[portalCardClass({ accent: 'blue' }), 'rounded-2xl']"
    :ui="{ body: 'space-y-3 p-4' }"
  >
    <div class="flex flex-wrap items-center gap-2">
      <SearchField
        :model-value="search"
        label="Stundennachweise suchen"
        placeholder="Termin, Dozent, Notiz …"
        maxlength="120"
        class="min-w-44 flex-1 basis-52"
        @update:model-value="emit('update:search', String($event ?? ''))"
      />
      <USelect
        :model-value="sortBy"
        :items="[...sortItems]"
        value-key="value"
        label-key="label"
        aria-label="Sortierung"
        class="max-w-44"
        :disabled="loading || busy"
        @update:model-value="emit('update:sortBy', String($event ?? 'date_desc') as TimesheetSortOrder)"
      />
      <div class="flex flex-wrap gap-1.5" role="group" aria-label="Statusfilter">
        <UButton
          type="button"
          size="sm"
          class="rounded-full"
          :color="stateFilter === '' ? 'primary' : 'neutral'"
          :variant="stateFilter === '' ? 'solid' : 'outline'"
          @click="emit('update:stateFilter', '')"
        >
          Alle ({{ sortedItems.length }})
        </UButton>
        <UButton
          v-for="s in timesheetStates"
          :key="s"
          type="button"
          size="sm"
          class="rounded-full"
          :color="stateFilter === s ? 'primary' : 'neutral'"
          :variant="stateFilter === s ? 'solid' : 'outline'"
          @click="emit('update:stateFilter', s)"
        >
          {{ timesheetStateLabels[s] }} ({{ stateCounts[s] }})
        </UButton>
      </div>
    </div>
    <div class="flex flex-wrap items-center justify-between gap-2 text-sm">
      <UCheckbox
        v-if="filteredItems.length"
        :model-value="filteredItems.length > 0 && selectedCount === filteredItems.length"
        :disabled="busy"
        :label="`Alle auswählen (${filteredItems.length})`"
        @update:model-value="$event === true ? emit('selectAll') : emit('clearSelection')"
      />
      <UBadge color="neutral" variant="outline" class="tabular-nums" aria-live="polite">
        {{ summaryMinutes.selected ? 'Auswahl' : 'Gefiltert' }}: Netto
        {{ formatTimesheetMinutes(summaryMinutes.net) }} · Pause
        {{ formatTimesheetMinutes(summaryMinutes.pause) }}
      </UBadge>
    </div>
  </UCard>

  <BulkSelectionBar
    :count="selectedCount"
    :total="filteredItems.length"
    :busy="busy"
    @select-all="emit('selectAll')"
    @clear="emit('clearSelection')"
  >
    <UBadge color="neutral" variant="outline" class="tabular-nums">
      Netto {{ formatTimesheetMinutes(summaryMinutes.net) }} · Pause
      {{ formatTimesheetMinutes(summaryMinutes.pause) }}
    </UBadge>
    <template #actions>
      <UButton
        v-if="selectedDraftItems.length"
        size="sm"
        color="primary"
        variant="solid"
        class="rounded-full"
        :disabled="busy"
        @click="emit('manageBatch', selectedDraftItems, 'submit')"
      >
        Auswahl einreichen ({{ selectedDraftItems.length }})
      </UButton>
      <UButton
        v-if="canReview && selectedSubmittedItems.length"
        size="sm"
        color="primary"
        variant="solid"
        class="rounded-full"
        :disabled="busy"
        @click="emit('manageBatch', selectedSubmittedItems, 'approve')"
      >
        Auswahl freigeben ({{ selectedSubmittedItems.length }})
      </UButton>
      <UButton
        v-if="canReview && selectedSubmittedItems.length"
        size="sm"
        color="error"
        variant="solid"
        class="rounded-full"
        :disabled="busy"
        @click="emit('openDecision', selectedSubmittedItems, 'reject')"
      >
        Auswahl ablehnen ({{ selectedSubmittedItems.length }})
      </UButton>
      <UButton
        v-if="canReview && selectedApprovedItems.length"
        size="sm"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="busy"
        @click="emit('openDecision', selectedApprovedItems, 'request_correction')"
      >
        Korrektur anfordern ({{ selectedApprovedItems.length }})
      </UButton>
    </template>
  </BulkSelectionBar>

  <AsyncState
    v-if="!sortedItems.length"
    state="empty"
    message="Keine Stundennachweise im gewählten Zeitraum."
  />
  <AsyncState
    v-else-if="!filteredItems.length"
    state="empty"
    message="Keine Stundennachweise entsprechen den aktuellen Filtern."
  />
  <UCard
    v-else
    :class="[portalCardClass({ accent: 'yellow' }), 'overflow-hidden rounded-2xl']"
    :ui="{ body: 'p-0' }"
  >
    <ul class="divide-y divide-hairline/80">
      <li
        v-for="item in filteredItems"
        :key="item.id"
        class="list-row-virtual flex flex-wrap items-start gap-3 p-4 text-sm wrap-anywhere"
      >
        <UCheckbox
          :model-value="selectedSet.has(item.id)"
          :disabled="busy"
          :aria-label="item.title + ' auswählen'"
          @update:model-value="emit('toggleSelection', item.id, $event === true)"
        />
        <div class="min-w-0 flex-1 space-y-1">
          <div class="flex flex-wrap items-center gap-2">
            <strong class="font-semibold">{{ item.title }}</strong>
            <UBadge :color="timesheetStateColor(item.state)" variant="soft">{{
              timesheetStateLabels[item.state]
            }}</UBadge>
          </div>
          <p class="text-xs text-muted tabular-nums">
            {{ item.lecturer_name }} · {{ formatDateTimeDe(item.starts_at, item.time_zone) }} –
            {{ formatDateTimeDe(item.ends_at, item.time_zone) }} · Pause {{ item.break_minutes }} Min. · Netto
            {{ formatTimesheetMinutes(item.minutes) }}
          </p>
          <p v-if="item.note" class="whitespace-pre-line">{{ item.note }}</p>
          <p v-if="item.review_note" class="text-xs text-muted">Prüfvermerk: {{ item.review_note }}</p>
        </div>
        <div class="flex flex-wrap items-center gap-2">
          <UButton
            v-if="item.lecturer_id === actorId && (item.state === 'draft' || item.state === 'rejected')"
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="emit('editEntry', item)"
          >
            Bearbeiten
          </UButton>
          <UButton
            v-if="item.lecturer_id === actorId && item.state === 'draft'"
            size="sm"
            color="primary"
            variant="solid"
            class="rounded-full"
            :disabled="busy"
            @click="emit('manageBatch', [item], 'submit')"
          >
            Einreichen
          </UButton>
          <template v-if="canReview && item.state === 'submitted'">
            <UButton
              size="sm"
              color="primary"
              variant="solid"
              class="rounded-full"
              :disabled="busy"
              @click="emit('manageBatch', [item], 'approve')"
            >
              Freigeben
            </UButton>
            <UButton
              size="sm"
              color="error"
              variant="solid"
              class="rounded-full"
              :disabled="busy"
              @click="emit('openDecision', [item], 'reject')"
            >
              Ablehnen
            </UButton>
          </template>
          <UButton
            v-if="canReview && item.state === 'approved'"
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="emit('openDecision', [item], 'request_correction')"
          >
            Korrektur anfordern
          </UButton>
          <UButton
            size="sm"
            color="neutral"
            variant="ghost"
            icon="i-lucide-history"
            class="rounded-full"
            @click="emit('openHistory', item)"
          >
            Verlauf
          </UButton>
        </div>
      </li>
    </ul>
  </UCard>
</template>
