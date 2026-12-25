<script setup lang="ts">
import { computed } from 'vue'
import BulkSelectionBar from '~/components/molecules/BulkSelectionBar.vue'
import ContractToolbar from '~/components/molecules/ContractToolbar.vue'
import ContractsWorkspaceFilterPopover from '~/components/organisms/ContractsWorkspaceFilterPopover.vue'
import type { FilterPreset } from '~/lib/saved-presets'
import { portalCardClass } from '~/lib/tones'

type StatusFilter = 'all' | 'active' | 'expiring' | 'inactive' | 'expired'
type KindFilter = 'all' | 'master' | 'addendum'
type AckFilter = 'all' | 'acknowledged' | 'pending'
type SortBy = 'newest' | 'oldest' | 'title' | 'expiry' | 'person'

interface ContractFilterPreset {
  query: string
  statusFilter: StatusFilter
  kindFilter: KindFilter
  ackFilter: AckFilter
  sortBy: SortBy
  mine: boolean
}

interface ContractFilterPill {
  key: string
  label: string
  clear: () => void
}

interface ContractKpis {
  total: number
  active: number
  expiring: number
  pendingAck: number
}

const props = defineProps<{
  kpis: ContractKpis
  refreshing: boolean
  query: string
  filteredCount: number
  target?: string
  manager: boolean
  mine: boolean
  busy: boolean
  filterOpen: boolean
  popoverFilterCount: number
  statusFilter: StatusFilter
  kindFilter: KindFilter
  ackFilter: AckFilter
  sortBy: SortBy
  hasUser: boolean
  presetName: string
  presets: readonly FilterPreset<ContractFilterPreset>[]
  activeFilters: readonly ContractFilterPill[]
  showBulkBar: boolean
  selectedCount: number
  visibleSelectableCount: number
  eligibleDownloadCount: number
  eligibleAcknowledgeCount: number
  eligibleActivateCount: number
  eligibleDeactivateCount: number
  canDeleteContract: boolean
  error: string
  notice: string
}>()

const emit = defineEmits<{
  'update:query': [value: string]
  'update:filterOpen': [value: boolean]
  'update:statusFilter': [value: StatusFilter]
  'update:kindFilter': [value: KindFilter]
  'update:ackFilter': [value: AckFilter]
  'update:sortBy': [value: SortBy]
  'update:presetName': [value: string]
  resetLimit: []
  toggleMine: []
  retry: []
  resetAllFilters: []
  savePreset: []
  applyPreset: [preset: FilterPreset<ContractFilterPreset>]
  removePreset: [id: string]
  selectAll: []
  clearSelection: []
  exportCsv: [onlySelected: boolean]
  downloadSelected: []
  requestBulk: [mode: 'activate' | 'deactivate' | 'acknowledge']
  startBulkDelete: []
}>()

const queryModel = computed({
  get: () => props.query,
  set: (value: string) => emit('update:query', value),
})

function resetKpiFilters() {
  emit('update:statusFilter', 'all')
  emit('update:ackFilter', 'all')
}
</script>
<template>
  <UCard :class="portalCardClass({ accent: 'mint' })" :ui="{ body: 'grid min-w-0 gap-3 p-5' }">
    <div class="flex flex-wrap items-center gap-2" role="group" aria-label="Vertragskennzahlen">
      <UButton
        size="sm"
        class="min-h-11 rounded-full px-2.5 text-xs tabular-nums lg:min-h-7"
        :color="statusFilter === 'all' && ackFilter === 'all' ? 'primary' : 'neutral'"
        :variant="statusFilter === 'all' && ackFilter === 'all' ? 'solid' : 'outline'"
        :aria-pressed="statusFilter === 'all' && ackFilter === 'all'"
        @click="resetKpiFilters"
      >
        Gesamt: {{ kpis.total }}
      </UButton>
      <UButton
        size="sm"
        class="min-h-11 rounded-full px-2.5 text-xs tabular-nums lg:min-h-7"
        :color="statusFilter === 'active' ? 'primary' : 'neutral'"
        :variant="statusFilter === 'active' ? 'soft' : 'outline'"
        :aria-pressed="statusFilter === 'active'"
        @click="emit('update:statusFilter', statusFilter === 'active' ? 'all' : 'active')"
      >
        Aktiv: {{ kpis.active }}
      </UButton>
      <UButton
        size="sm"
        class="min-h-11 rounded-full px-2.5 text-xs tabular-nums lg:min-h-7"
        :color="statusFilter === 'expiring' ? 'primary' : 'neutral'"
        :variant="statusFilter === 'expiring' ? 'soft' : 'outline'"
        :aria-pressed="statusFilter === 'expiring'"
        @click="emit('update:statusFilter', statusFilter === 'expiring' ? 'all' : 'expiring')"
      >
        Bald ablaufend (≤ 30 Tage): {{ kpis.expiring }}
      </UButton>
      <UButton
        size="sm"
        class="min-h-11 rounded-full px-2.5 text-xs tabular-nums lg:min-h-7"
        :color="ackFilter === 'pending' ? 'primary' : 'neutral'"
        :variant="ackFilter === 'pending' ? 'soft' : 'outline'"
        :aria-pressed="ackFilter === 'pending'"
        @click="emit('update:ackFilter', ackFilter === 'pending' ? 'all' : 'pending')"
      >
        Bestätigung offen: {{ kpis.pendingAck }}
      </UButton>
      <UBadge v-if="refreshing" color="neutral" variant="outline">Aktualisiert …</UBadge>
    </div>
    <div class="flex flex-wrap items-center gap-3">
      <div class="min-w-0 flex-1 space-y-2">
        <ContractToolbar
          v-model:query="queryModel"
          :count="filteredCount"
          :target="target"
          :manager="manager"
          :mine="mine"
          :busy="busy || refreshing"
          @reset-limit="emit('resetLimit')"
          @toggle-mine="emit('toggleMine')"
          @retry="emit('retry')"
        />
      </div>
      <ContractsWorkspaceFilterPopover
        :open="filterOpen"
        :popover-filter-count="popoverFilterCount"
        :status-filter="statusFilter"
        :kind-filter="kindFilter"
        :ack-filter="ackFilter"
        :sort-by="sortBy"
        :busy="busy"
        :has-user="hasUser"
        :preset-name="presetName"
        :presets="presets"
        @update:open="emit('update:filterOpen', $event)"
        @update:status-filter="emit('update:statusFilter', $event)"
        @update:kind-filter="emit('update:kindFilter', $event)"
        @update:ack-filter="emit('update:ackFilter', $event)"
        @update:sort-by="emit('update:sortBy', $event)"
        @update:preset-name="emit('update:presetName', $event)"
        @reset-all-filters="emit('resetAllFilters')"
        @save-preset="emit('savePreset')"
        @apply-preset="emit('applyPreset', $event)"
        @remove-preset="emit('removePreset', $event)"
      />
    </div>
    <div v-if="activeFilters.length" class="flex flex-wrap items-center gap-1.5">
      <UButton
        v-for="pill in activeFilters"
        :key="pill.key"
        size="sm"
        color="neutral"
        variant="soft"
        trailing-icon="i-lucide-x"
        class="min-h-11 gap-1 rounded-full px-2.5 text-xs lg:min-h-7"
        :disabled="busy"
        @click="pill.clear()"
      >
        {{ pill.label }}
      </UButton>
      <UButton
        v-if="activeFilters.length > 1"
        size="sm"
        color="neutral"
        variant="ghost"
        class="min-h-11 rounded-full px-2.5 text-xs lg:min-h-7"
        :disabled="busy"
        @click="emit('resetAllFilters')"
      >
        Filter zurücksetzen
      </UButton>
    </div>
    <BulkSelectionBar
      v-if="showBulkBar"
      :count="selectedCount"
      :total="visibleSelectableCount"
      :busy="busy"
      always-show
      @select-all="emit('selectAll')"
      @clear="emit('clearSelection')"
    >
      <template v-if="selectedCount" #actions>
        <UButton
          size="sm"
          color="neutral"
          variant="outline"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="busy"
          @click="emit('exportCsv', true)"
        >
          Auswahl CSV ({{ selectedCount }})
        </UButton>
        <UButton
          v-if="eligibleDownloadCount"
          size="sm"
          color="neutral"
          variant="outline"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="busy"
          @click="emit('downloadSelected')"
        >
          Auswahl PDF ({{ eligibleDownloadCount }})
        </UButton>
        <UButton
          v-if="eligibleAcknowledgeCount"
          size="sm"
          color="primary"
          variant="solid"
          icon="i-lucide-check-check"
          class="rounded-full btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
          :disabled="busy"
          @click="emit('requestBulk', 'acknowledge')"
        >
          Empfang bestätigen ({{ eligibleAcknowledgeCount }})
        </UButton>
        <template v-if="manager && !mine">
          <UButton
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy || !eligibleActivateCount"
            @click="emit('requestBulk', 'activate')"
          >
            Aktivieren ({{ eligibleActivateCount }})
          </UButton>
          <UButton
            size="sm"
            color="error"
            variant="solid"
            class="rounded-full"
            :disabled="busy || !eligibleDeactivateCount"
            @click="emit('requestBulk', 'deactivate')"
          >
            Beenden ({{ eligibleDeactivateCount }})
          </UButton>
          <UButton
            v-if="canDeleteContract"
            size="sm"
            color="error"
            variant="solid"
            icon="i-lucide-trash-2"
            class="rounded-full"
            :disabled="busy"
            @click="emit('startBulkDelete')"
          >
            Endgültig löschen ({{ selectedCount }})
          </UButton>
        </template>
      </template>
    </BulkSelectionBar>
    <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
    <UAlert v-if="notice" color="success" variant="subtle" role="status" :description="notice" />
  </UCard>
</template>
