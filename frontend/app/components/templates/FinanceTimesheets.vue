<script setup lang="ts">
import { useRoute } from '#app'
import { defineAsyncComponent } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FinanceTimesheetsListCard from '~/components/organisms/FinanceTimesheetsListCard.vue'
import FinanceTimesheetsToolbar from '~/components/organisms/FinanceTimesheetsToolbar.vue'
import { useFinanceTimesheets } from '~/composables/finance/useFinanceTimesheets'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import type { FinanceMode } from '~/lib/finance'

const FinanceTimesheetsEditorModal = defineAsyncComponent(
  () => import('~/components/organisms/FinanceTimesheetsEditorModal.vue'),
)
const FinanceTimesheetsHistoryModal = defineAsyncComponent(
  () => import('~/components/organisms/FinanceTimesheetsHistoryModal.vue'),
)
const FinanceTimesheetsDecisionModal = defineAsyncComponent(
  () => import('~/components/organisms/FinanceTimesheetsDecisionModal.vue'),
)

const props = defineProps<{ mode: FinanceMode }>()
const route = useRoute()
const client = usePortal()
const { session, permissions, authenticated } = usePortalAuth()
const queryParam = (value: unknown) => (typeof value === 'string' ? value : undefined)

const {
  actorId,
  period,
  showAll,
  canReview,
  timeZone,
  loading,
  busy,
  failure,
  notice,
  errorText,
  loadedOnce,
  search,
  sortBy,
  sortItems,
  stateFilter,
  selectedSet,
  editableSessions,
  editableSessionItems,
  periodValid,
  sortedItems,
  stateCounts,
  filteredItems,
  selectedItems,
  selectedDraftItems,
  selectedSubmittedItems,
  selectedApprovedItems,
  summaryMinutes,
  applyPeriodPreset,
  editorOpen,
  editorError,
  editorVersion,
  editorDraft,
  editorSession,
  editorZone,
  historyOpen,
  historyTarget,
  historyItems,
  historyLoading,
  historyError,
  decisionOpen,
  decisionAction,
  decisionTargets,
  decisionReason,
  decisionError,
  decisionReasonValid,
  load,
  toggleAllLecturers,
  toggleSelection,
  selectAllFiltered,
  clearSelection,
  openNewEntry,
  openEditEntry,
  onEditorSessionChange,
  submitEditor,
  runManageBatch,
  openDecisionDialog,
  confirmDecision,
  openHistory,
  onExportSelect,
} = useFinanceTimesheets(props, {
  client,
  session,
  permissions,
  authenticated,
  initialQuery: {
    from: queryParam(route.query.from),
    until: queryParam(route.query.until),
    timesheet: queryParam(route.query.timesheet),
  },
})
</script>

<template>
  <section class="space-y-4" aria-label="Stundennachweise">
    <FinanceTimesheetsToolbar
      v-model:period-from="period.from"
      v-model:period-until="period.until"
      :period-valid="periodValid"
      :editable-session-count="editableSessions.length"
      :filtered-count="filteredItems.length"
      :selected-count="selectedItems.length"
      :can-review="canReview"
      :show-all="showAll"
      :loading="loading"
      :busy="busy"
      @new-entry="openNewEntry()"
      @export-select="onExportSelect"
      @preset="applyPeriodPreset"
      @refresh="load(undefined, true)"
      @toggle-all="toggleAllLecturers"
    />

    <UAlert v-if="notice" color="success" variant="soft" role="status" :title="notice" />
    <UAlert v-if="errorText" color="error" variant="soft" role="alert" :title="errorText" />

    <AsyncState v-if="failure" :state="failure" @retry="load(undefined, true)" />
    <AsyncState v-else-if="loading && !loadedOnce" state="loading" variant="rows" :count="4" />
    <FinanceTimesheetsListCard
      v-else
      v-model:search="search"
      v-model:sort-by="sortBy"
      v-model:state-filter="stateFilter"
      :actor-id="actorId"
      :can-review="canReview"
      :loading="loading"
      :busy="busy"
      :editable-sessions="editableSessions"
      :sorted-items="sortedItems"
      :filtered-items="filteredItems"
      :selected-set="selectedSet"
      :selected-count="selectedItems.length"
      :selected-draft-items="selectedDraftItems"
      :selected-submitted-items="selectedSubmittedItems"
      :selected-approved-items="selectedApprovedItems"
      :state-counts="stateCounts"
      :summary-minutes="summaryMinutes"
      :sort-items="sortItems"
      @new-entry="openNewEntry"
      @edit-entry="openEditEntry"
      @toggle-selection="toggleSelection"
      @select-all="selectAllFiltered"
      @clear-selection="clearSelection"
      @manage-batch="runManageBatch"
      @open-decision="openDecisionDialog"
      @open-history="openHistory"
    />

    <FinanceTimesheetsEditorModal
      v-if="editorOpen"
      v-model:open="editorOpen"
      v-model:starts-local="editorDraft.starts_local"
      v-model:ends-local="editorDraft.ends_local"
      v-model:break-minutes="editorDraft.break_minutes"
      v-model:note="editorDraft.note"
      :version="editorVersion"
      :session-title="editorSession?.title"
      :editor-zone="editorZone"
      :session-id="editorDraft.session_id"
      :editable-session-items="editableSessionItems"
      :error="editorError"
      :busy="busy"
      @session-change="onEditorSessionChange"
      @submit="submitEditor"
    />

    <FinanceTimesheetsHistoryModal
      v-if="historyOpen"
      v-model:open="historyOpen"
      :target="historyTarget"
      :time-zone="timeZone"
      :items="historyItems"
      :loading="historyLoading"
      :error="historyError"
      @retry="historyTarget && openHistory(historyTarget)"
    />

    <FinanceTimesheetsDecisionModal
      v-if="decisionOpen"
      v-model:open="decisionOpen"
      v-model:reason="decisionReason"
      :action="decisionAction"
      :target-count="decisionTargets.length"
      :reason-valid="decisionReasonValid"
      :error="decisionError"
      :busy="busy"
      @confirm="confirmDecision"
    />
  </section>
</template>
