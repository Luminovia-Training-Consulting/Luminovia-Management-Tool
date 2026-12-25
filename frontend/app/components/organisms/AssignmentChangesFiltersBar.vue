<script setup lang="ts">
import SearchField from '~/components/atoms/SearchField.vue'
import type {
  AssignmentChangeStatus,
  AssignmentFilterKey,
  AssignmentListSort,
  AssignmentReleaseStatus,
} from '~/composables/changes/useAssignmentChanges'

defineProps<{
  releases: boolean
  history: boolean
  busy: boolean
  listSearch: string
  statusFilter: 'all' | AssignmentChangeStatus
  withdrawalStatusFilter: 'all' | AssignmentReleaseStatus
  sortBy: AssignmentListSort
  statusFilterItems: readonly { label: string; value: 'all' | AssignmentChangeStatus }[]
  withdrawalStatusFilterItems: readonly { label: string; value: 'all' | AssignmentReleaseStatus }[]
  sortByItems: readonly { label: string; value: AssignmentListSort }[]
  myDecisionOnly: boolean
  cancelOnly: boolean
  coordinationOnly: boolean
  myDecisionCount: number
  activeFilters: readonly { key: AssignmentFilterKey; label: string }[]
  hasExportableRows: boolean
  currentSelectionCount: number
  selectedCasesCount: number
  selectedApproveCount: number
  selectedRejectCount: number
}>()

const emit = defineEmits<{
  'update:listSearch': [value: string]
  'update:statusFilter': [value: 'all' | AssignmentChangeStatus]
  'update:withdrawalStatusFilter': [value: 'all' | AssignmentReleaseStatus]
  'update:sortBy': [value: AssignmentListSort]
  'update:myDecisionOnly': [value: boolean]
  'update:cancelOnly': [value: boolean]
  'update:coordinationOnly': [value: boolean]
  clearFilter: [key: AssignmentFilterKey]
  resetFilters: []
  selectAllVisible: []
  openApprove: []
  openReject: []
  exportSelectedCsv: []
  openBulkWithdraw: []
  clearSelection: []
}>()
</script>

<template>
  <div class="grid gap-3">
    <div class="grid gap-3 sm:grid-cols-[minmax(0,1fr)_auto_auto]">
      <SearchField
        :model-value="listSearch"
        label="Einträge durchsuchen"
        placeholder="Titel, Lehrkraft oder Grund suchen"
        @update:model-value="emit('update:listSearch', String($event ?? ''))"
      />
      <USelect
        v-if="!releases"
        :model-value="statusFilter"
        :items="[...statusFilterItems]"
        value-key="value"
        label-key="label"
        aria-label="Status filtern"
        class="w-full"
        @update:model-value="
          emit('update:statusFilter', String($event ?? 'all') as 'all' | AssignmentChangeStatus)
        "
      />
      <USelect
        v-else
        :model-value="withdrawalStatusFilter"
        :items="[...withdrawalStatusFilterItems]"
        value-key="value"
        label-key="label"
        aria-label="Rücktritt-Status filtern"
        class="w-full"
        @update:model-value="
          emit('update:withdrawalStatusFilter', String($event ?? 'all') as 'all' | AssignmentReleaseStatus)
        "
      />
      <USelect
        :model-value="sortBy"
        :items="[...sortByItems]"
        value-key="value"
        label-key="label"
        aria-label="Sortierung"
        class="w-full"
        @update:model-value="emit('update:sortBy', String($event ?? 'newest') as AssignmentListSort)"
      />
    </div>
    <div v-if="!releases || activeFilters.length" class="flex flex-wrap items-center gap-2">
      <template v-if="!releases">
        <UButton
          v-if="!history"
          type="button"
          :color="myDecisionOnly ? 'primary' : 'neutral'"
          :variant="myDecisionOnly ? 'solid' : 'outline'"
          size="sm"
          class="min-h-11 rounded-full px-3 text-xs tabular-nums lg:h-7 lg:min-h-7"
          :aria-pressed="myDecisionOnly"
          @click="emit('update:myDecisionOnly', !myDecisionOnly)"
        >
          Meine Entscheidung offen
          <span v-if="myDecisionCount > 0" class="ms-1 opacity-80">({{ myDecisionCount }})</span>
        </UButton>
        <UButton
          type="button"
          :color="cancelOnly ? 'primary' : 'neutral'"
          :variant="cancelOnly ? 'solid' : 'outline'"
          size="sm"
          class="min-h-11 rounded-full px-3 text-xs lg:h-7 lg:min-h-7"
          :aria-pressed="cancelOnly"
          @click="emit('update:cancelOnly', !cancelOnly)"
        >
          Nur Stornierungen
        </UButton>
        <UButton
          type="button"
          :color="coordinationOnly ? 'primary' : 'neutral'"
          :variant="coordinationOnly ? 'solid' : 'outline'"
          size="sm"
          class="min-h-11 rounded-full px-3 text-xs lg:h-7 lg:min-h-7"
          :aria-pressed="coordinationOnly"
          @click="emit('update:coordinationOnly', !coordinationOnly)"
        >
          Abstimmung offen
        </UButton>
      </template>
      <UButton
        v-for="pill in activeFilters"
        :key="pill.key"
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        trailing-icon="i-lucide-x"
        class="min-h-11 gap-1 rounded-full px-2.5 text-xs lg:h-7 lg:min-h-7"
        @click="emit('clearFilter', pill.key)"
      >
        {{ pill.label }}
      </UButton>
      <UButton
        v-if="activeFilters.length"
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        class="min-h-11 rounded-full px-2.5 text-xs lg:h-7 lg:min-h-7"
        @click="emit('resetFilters')"
      >
        Filter zurücksetzen
      </UButton>
    </div>
    <div
      v-if="hasExportableRows"
      role="region"
      aria-label="Mehrfachauswahl-Aktionen"
      class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-hairline/80 bg-surface-muted/40 px-3 py-2 text-xs"
    >
      <span class="font-medium tabular-nums">{{ currentSelectionCount }} ausgewählt</span>
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          :disabled="busy"
          @click="emit('selectAllVisible')"
        >
          Alle auswählen
        </UButton>
        <UButton
          v-if="!releases && !history && selectedApproveCount"
          color="primary"
          variant="soft"
          size="sm"
          class="ring-1 ring-inset ring-primary/25"
          :disabled="busy"
          @click="emit('openApprove')"
        >
          Genehmigen / Zustimmen ({{ selectedApproveCount }})
        </UButton>
        <UButton
          v-if="!releases && !history && selectedRejectCount"
          color="error"
          variant="solid"
          size="sm"
          :disabled="busy"
          @click="emit('openReject')"
        >
          Ablehnen ({{ selectedRejectCount }})
        </UButton>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          :disabled="busy || currentSelectionCount === 0"
          @click="emit('exportSelectedCsv')"
        >
          Auswahl CSV ({{ currentSelectionCount }})
        </UButton>
        <UButton
          v-if="!releases && !history"
          color="neutral"
          variant="outline"
          size="sm"
          :disabled="busy || selectedCasesCount === 0"
          @click="emit('openBulkWithdraw')"
        >
          Zurückziehen ({{ selectedCasesCount }})
        </UButton>
        <UButton
          color="neutral"
          variant="ghost"
          size="sm"
          :disabled="busy || currentSelectionCount === 0"
          @click="emit('clearSelection')"
        >
          Auswahl leeren
        </UButton>
      </div>
    </div>
  </div>
</template>
