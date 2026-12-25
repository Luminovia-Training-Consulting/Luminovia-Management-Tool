<script setup lang="ts">
import { useRouter } from '#app'
import { defineAsyncComponent } from 'vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CasePagination from '~/components/molecules/CasePagination.vue'
import AssignmentChangePicker from '~/components/organisms/AssignmentChangePicker.vue'
import AssignmentChangesFiltersBar from '~/components/organisms/AssignmentChangesFiltersBar.vue'
import AssignmentChangesList from '~/components/organisms/AssignmentChangesList.vue'
import { useAssignmentChanges } from '~/composables/changes/useAssignmentChanges'
import { useInstallation } from '~/composables/useInstallation'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useScopedRpc } from '~/composables/useScopedRpc'
import { useSessionRoles } from '~/composables/useSessionRoles'
import type { ChangeScope } from '~/lib/assignment-changes'

const AssignmentChangesDecisionModal = defineAsyncComponent(
  () => import('~/components/organisms/AssignmentChangesDecisionModal.vue'),
)
const AssignmentChangesBulkWithdrawModal = defineAsyncComponent(
  () => import('~/components/organisms/AssignmentChangesBulkWithdrawModal.vue'),
)

const props = defineProps<{ scope: ChangeScope; history: boolean; begin: boolean; cancel: boolean }>()
const router = useRouter()
const { permissions } = usePortalAuth()
const { roles } = useSessionRoles()
const { capabilities } = useInstallation()
const { request, online, refresh } = useScopedRpc()

const {
  manage,
  canOpenOrders,
  canPrepareChanges,
  selected,
  form,
  filter,
  listSearch,
  statusFilter,
  withdrawalStatusFilter,
  cancelOnly,
  coordinationOnly,
  myDecisionOnly,
  caseDetails,
  sortBy,
  busy,
  failure,
  notice,
  selectedCaseIds,
  selectedWithdrawalIds,
  nextShiftKey,
  bulkWithdrawOpen,
  bulkWithdrawLoading,
  bulkWithdrawNote,
  bulkWithdrawError,
  eligibleWithdrawals,
  skippedWithdrawCount,
  decisionDialog,
  needsMyDecision,
  statusFilterItems,
  withdrawalStatusFilterItems,
  sortByItems,
  picking,
  releases,
  page,
  scoped,
  cases,
  caseState,
  reload,
  withdrawals,
  withdrawState,
  reloadWithdrawals,
  options,
  pickerState,
  reloadPicker,
  visible,
  myDecisionCount,
  filteredCases,
  filteredWithdrawals,
  activeFilters,
  clearFilter,
  resetFilters,
  selectedCases,
  selectedApproveTargets,
  selectedRejectTargets,
  openDecisionDialog,
  confirmDecisionDialog,
  currentSelectionCount,
  toggleSelectRow,
  selectAllVisible,
  clearSelection,
  hasExportableRows,
  exportCurrentCsv,
  reloadCurrentList,
  openBulkWithdraw,
  confirmBulkWithdraw,
  next,
  forward,
  backward,
  beginPicking,
  changeTab,
  start,
  submit,
  review,
  location,
} = useAssignmentChanges(props, {
  permissions,
  roles,
  request,
  online,
  refresh,
  navigate: (path) => router.push(path),
})
</script>

<template>
  <div class="grid min-w-0 gap-4">
    <PageHeader
      :level="2"
      accent="yellow"
      eyebrow="Auftragsänderungen"
      title="Änderungen & Rücktritte"
      description="Termin- und Honoraränderungen abstimmen, vorbereiten und dokumentieren."
    >
      <template #actions>
        <UButton
          v-if="canPrepareChanges && !props.history && !picking"
          color="neutral"
          variant="outline"
          class="rounded-full border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20"
          @click="beginPicking"
          >Änderung vorbereiten</UButton
        >
        <UButton v-if="scoped" color="neutral" variant="outline" class="rounded-full" to="/changes">
          Alle Änderungsanträge
        </UButton>
        <UButton v-if="canOpenOrders" color="neutral" variant="outline" class="rounded-full" to="/orders">
          Bestätigte Aufträge
        </UButton>
        <UButton
          v-if="capabilities?.lms"
          color="primary"
          variant="soft"
          class="rounded-full ring-1 ring-inset ring-primary/25"
          to="/delivery"
        >
          Klassenbuch
        </UButton>
      </template>
    </PageHeader>
    <UAlert v-if="notice" color="success" variant="subtle" role="status" :description="notice" />
    <div
      class="flex flex-wrap items-center justify-between gap-2 rounded-2xl border border-hairline/80 bg-surface-muted/40 p-2"
    >
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          v-for="view in [false, true]"
          :key="String(view)"
          size="sm"
          class="rounded-full"
          :color="view === props.history && !picking && !releases ? 'primary' : 'neutral'"
          :variant="view === props.history && !picking && !releases ? 'solid' : 'ghost'"
          :to="location(view)"
          @click="changeTab(false)"
        >
          {{ view ? 'Verlauf' : 'Offene Änderungen' }}
        </UButton>
        <UButton
          v-if="!scoped"
          size="sm"
          class="rounded-full"
          :color="releases ? 'primary' : 'neutral'"
          :variant="releases ? 'solid' : 'ghost'"
          :aria-pressed="releases"
          @click="changeTab(!releases)"
          >Rücktritte</UButton
        >
      </div>
      <div v-if="!picking" class="flex flex-wrap items-center gap-2">
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="!hasExportableRows"
          @click="exportCurrentCsv(false)"
        >
          CSV-Export
        </UButton>
        <UButton
          type="button"
          square
          color="primary"
          variant="soft"
          icon="i-lucide-refresh-cw"
          aria-label="Aktualisieren"
          class="size-11 justify-center rounded-full ring-1 ring-inset ring-primary/25"
          :disabled="busy"
          @click="reloadCurrentList"
        />
      </div>
    </div>
    <AssignmentChangesFiltersBar
      v-if="online && !picking"
      v-model:list-search="listSearch"
      v-model:status-filter="statusFilter"
      v-model:withdrawal-status-filter="withdrawalStatusFilter"
      v-model:sort-by="sortBy"
      v-model:my-decision-only="myDecisionOnly"
      v-model:cancel-only="cancelOnly"
      v-model:coordination-only="coordinationOnly"
      :releases="releases"
      :history="props.history"
      :busy="busy"
      :status-filter-items="statusFilterItems"
      :withdrawal-status-filter-items="withdrawalStatusFilterItems"
      :sort-by-items="sortByItems"
      :my-decision-count="myDecisionCount"
      :active-filters="activeFilters"
      :has-exportable-rows="hasExportableRows"
      :current-selection-count="currentSelectionCount"
      :selected-cases-count="selectedCases.length"
      :selected-approve-count="selectedApproveTargets.length"
      :selected-reject-count="selectedRejectTargets.length"
      @clear-filter="clearFilter"
      @reset-filters="resetFilters"
      @select-all-visible="selectAllVisible"
      @open-approve="openDecisionDialog('approve', selectedApproveTargets)"
      @open-reject="openDecisionDialog('reject', selectedRejectTargets)"
      @export-selected-csv="exportCurrentCsv(true)"
      @open-bulk-withdraw="openBulkWithdraw"
      @clear-selection="clearSelection"
    />
    <AsyncState
      v-if="!online"
      state="unavailable"
      message="Auftragsänderungen sind nur online verfügbar."
      @retry="refresh"
    />
    <AssignmentChangePicker
      v-else-if="picking"
      v-model:filter="filter"
      v-model:form="form"
      :options="options"
      :visible="visible"
      :picker-state="pickerState"
      :selected="selected"
      :manage="manage"
      :busy="busy"
      :failure="failure"
      @reload="reloadPicker"
      @start="start"
      @close="selected = undefined"
      @save="submit"
      @refresh="review"
    />
    <template v-else-if="releases && !withdrawals">
      <AsyncState :state="withdrawState" @retry="reloadWithdrawals" />
    </template>
    <template v-else-if="releases && !filteredWithdrawals.length">
      <AsyncState state="empty" message="Keine Rücktrittsanfragen." />
    </template>
    <AsyncState v-else-if="!releases && !cases" :state="caseState" @retry="reload" />
    <AsyncState
      v-else-if="!releases && !filteredCases.length"
      state="empty"
      message="Keine Auftragsänderungen in dieser Ansicht."
    />
    <AssignmentChangesList
      v-else
      :releases="releases"
      :history="props.history"
      :manage="manage"
      :can-open-orders="canOpenOrders"
      :busy="busy"
      :cases="filteredCases"
      :withdrawals="filteredWithdrawals"
      :case-details="caseDetails"
      :selected-case-ids="selectedCaseIds"
      :selected-withdrawal-ids="selectedWithdrawalIds"
      :needs-my-decision="needsMyDecision"
      @shift-pointerdown="nextShiftKey = $event"
      @toggle-select="toggleSelectRow"
      @decide="(action, detail) => openDecisionDialog(action, [detail])"
    />
    <CasePagination v-if="!picking" :page="page" :more="!!next" @previous="backward" @next="forward" />

    <AssignmentChangesDecisionModal
      v-if="decisionDialog"
      v-model:dialog="decisionDialog"
      :busy="busy"
      @confirm="confirmDecisionDialog"
    />
    <AssignmentChangesBulkWithdrawModal
      v-if="bulkWithdrawOpen"
      v-model:note="bulkWithdrawNote"
      :open="bulkWithdrawOpen"
      :busy="busy"
      :loading="bulkWithdrawLoading"
      :error="bulkWithdrawError"
      :eligible-withdrawals="eligibleWithdrawals"
      :skipped-withdraw-count="skippedWithdrawCount"
      @close="bulkWithdrawOpen = false"
      @confirm="confirmBulkWithdraw"
    />
  </div>
</template>
