<script setup lang="ts">
import type { TabsItem } from '@nuxt/ui'
import { computed, defineAsyncComponent, ref, watch } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import JobBoardColumn from '~/components/organisms/JobBoardColumn.vue'
import JobBoardHeader from '~/components/organisms/JobBoardHeader.vue'
import JobBoardWorkspaceBulkActionModals from '~/components/organisms/JobBoardWorkspaceBulkActionModals.vue'
import JobBoardWorkspaceBulkBar from '~/components/organisms/JobBoardWorkspaceBulkBar.vue'
import JobBoardWorkspaceBulkDeleteModal from '~/components/organisms/JobBoardWorkspaceBulkDeleteModal.vue'
import JobBoardWorkspaceFilters from '~/components/organisms/JobBoardWorkspaceFilters.vue'
import { useJobBoardWorkspace } from '~/composables/jobs/useJobBoardWorkspace'
import { usePortalAuth } from '~/composables/usePortalAuth'
import type { Offer } from '~/lib/job-board'
import { jobStatus } from '~/lib/jobs'

const JobMoveInspector = defineAsyncComponent(() => import('~/components/organisms/JobMoveInspector.vue'))
const JobWithdrawals = defineAsyncComponent(() => import('~/components/organisms/JobWithdrawals.vue'))
const JobAppeals = defineAsyncComponent(() => import('~/components/templates/JobAppeals.vue'))
const JobBoardTarget = defineAsyncComponent(() => import('~/components/templates/JobBoardTarget.vue'))
const JobCreateModal = defineAsyncComponent(() => import('~/components/templates/JobCreateModal.vue'))
const JobDirectEditDialog = defineAsyncComponent(
  () => import('~/components/templates/JobDirectEditDialog.vue'),
)
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

const { permissions } = usePortalAuth()
const canCreateJob = computed(() => permissions.value.includes('jobs.manage'))
const createOpen = ref(false)

const {
  targetKey,
  targeted,
  appeals,
  canBulkDeleteJobs,
  loadedCount,
  lecturersByJob,
  hasLecturers,
  query,
  selectedLecturer,
  statusFilter,
  capacityFilter,
  sortBy,
  refreshing,
  hasMore,
  loadingMore,
  loadMoreError,
  paginated,
  deleteTarget,
  editTarget,
  deletionCtx,
  visibleColumns,
  grouped,
  lecturerFilterItems,
  statusFilterItems,
  capacityFilterItems,
  sortItems,
  activeFilters,
  clearFilter,
  resetFilters,
  requests,
  decisionFailed,
  draft,
  drag,
  bulkMode,
  selectedIds,
  bulkDialog,
  bulkDuplicateOpen,
  bulkNotice,
  bulkDeleteOpen,
  bulkDeleteLoading,
  bulkDeleteError,
  bulkDeleteAck,
  bulkDeleteConfirmText,
  bulkDeleteItems,
  busy,
  status,
  feedback,
  failed,
  selectableVisibleOffers,
  selectedOffers,
  bulkDraftTargets,
  bulkPublishTargets,
  bulkArchiveTargets,
  bulkDeleteTargets,
  confirmableJobDeletes,
  canConfirmBulkJobDelete,
  activeBulkTargets,
  bulkSkippedCount,
  loadMore,
  refreshBoard,
  reloadBoard,
  setNextShiftKey,
  openRequests,
  decide,
  move,
  confirm,
  duplicateOffer,
  removeOffer,
  onSingleDeleted,
  editOffer,
  onCardEdited,
  exportBoardCsv,
  confirmBulkDuplicate,
  toggleSelect,
  selectAllVisible,
  selectColumn,
  clearSelection,
  openBulkDialog,
  openBulkDeleteJobs,
  executeBulkDeleteJobs,
  executeBulkAction,
} = useJobBoardWorkspace()

const mobileColumn = ref<Offer['status']>('draft')
watch(
  visibleColumns,
  (cols) => {
    if (cols.length && !cols.includes(mobileColumn.value)) {
      mobileColumn.value = cols[0]!
    }
  },
  { immediate: true },
)
const mobileColumnItems = computed<TabsItem[]>(() =>
  visibleColumns.value.map((column) => ({
    label: jobStatus[column],
    value: column,
    badge: grouped.value[column].length,
  })),
)
function onMobileColumnChange(next: string | number) {
  const value = String(next)
  if (visibleColumns.value.includes(value as Offer['status'])) {
    mobileColumn.value = value as Offer['status']
  }
}

function onJobCreated() {
  feedback.value = 'Auftrag erstellt.'
  refreshBoard()
}
</script>
<template>
  <JobAppeals v-if="appeals" />
  <JobBoardTarget v-else-if="targeted" :key="targetKey" />
  <div v-else class="flex min-w-0 items-start gap-5">
    <section class="grid min-w-0 flex-1 gap-4">
      <JobBoardHeader
        v-model:query="query"
        v-model:bulk-mode="bulkMode"
        :show-actions="!status"
        :can-create="canCreateJob"
        :busy="busy"
        :has-draft="!!draft"
        :loading="status === 'loading'"
        @create="createOpen = true"
        @open-requests="openRequests"
        @export-csv="exportBoardCsv(false)"
        @reload="refreshBoard"
      />
      <JobBoardWorkspaceFilters
        v-if="!status"
        v-model:selected-lecturer="selectedLecturer"
        v-model:status-filter="statusFilter"
        v-model:capacity-filter="capacityFilter"
        v-model:sort-by="sortBy"
        :has-lecturers="hasLecturers"
        :lecturer-filter-items="lecturerFilterItems"
        :status-filter-items="statusFilterItems"
        :capacity-filter-items="capacityFilterItems"
        :sort-items="sortItems"
        :active-filters="activeFilters"
        :refreshing="refreshing"
        :paginated="paginated"
        :loaded-count="loadedCount"
        :has-more="hasMore"
        @clear-filter="clearFilter"
        @reset-filters="resetFilters"
      />
      <JobBoardWorkspaceBulkBar
        v-if="!status && bulkMode"
        :busy="busy"
        :selected-count="selectedIds.size"
        :selected-offers-count="selectedOffers.length"
        :selectable-visible-count="selectableVisibleOffers.length"
        :bulk-publish-count="bulkPublishTargets.length"
        :bulk-draft-count="bulkDraftTargets.length"
        :bulk-archive-count="bulkArchiveTargets.length"
        :bulk-delete-count="bulkDeleteTargets.length"
        :can-bulk-delete-jobs="canBulkDeleteJobs"
        @select-all-visible="selectAllVisible"
        @open-bulk-dialog="openBulkDialog"
        @open-bulk-duplicate="bulkDuplicateOpen = true"
        @export-selected-csv="exportBoardCsv(true)"
        @open-bulk-delete="openBulkDeleteJobs"
        @clear-selection="clearSelection"
      />
      <UAlert v-if="feedback" color="success" variant="subtle" role="status" :title="feedback" />
      <UAlert
        v-if="bulkNotice"
        :color="bulkNotice.tone"
        variant="subtle"
        role="status"
        :title="bulkNotice.message"
      />
      <AsyncState
        v-if="status"
        :state="status"
        :variant="status === 'loading' ? 'kanban' : undefined"
        :count="status === 'loading' ? 4 : undefined"
        :class="status === 'loading' ? '[&>.grid]:xl:grid-cols-4' : undefined"
        @retry="reloadBoard"
      />
      <template v-else>
        <UTabs
          v-if="visibleColumns.length > 1"
          :model-value="mobileColumn"
          :items="mobileColumnItems"
          value-key="value"
          :content="false"
          size="xs"
          aria-label="Kanban-Spalte wählen"
          class="w-full min-w-0 sm:hidden"
          :ui="{ list: 'overflow-x-auto', trigger: 'shrink-0 whitespace-nowrap' }"
          @update:model-value="onMobileColumnChange"
        />
        <div
          :class="
            visibleColumns.length === 1
              ? 'grid min-w-0 max-w-2xl gap-4'
              : 'grid min-w-0 gap-4 sm:grid-cols-2 xl:grid-cols-4'
          "
          @pointerdown.capture="setNextShiftKey($event.shiftKey)"
        >
          <div
            v-for="column in visibleColumns"
            :key="column"
            :class="visibleColumns.length > 1 && column !== mobileColumn ? 'hidden sm:contents' : 'contents'"
          >
            <JobBoardColumn
              :status="column"
              :cards="grouped[column]"
              :busy="busy || !!draft"
              :drag="drag"
              :lecturers="lecturersByJob"
              :bulk-mode="bulkMode"
              :can-bulk-delete="canBulkDeleteJobs"
              :selected-ids="selectedIds"
              @move="move"
              @drag="drag = $event"
              @drop="drag && move(drag, $event)"
              @toggle-select="toggleSelect"
              @select-column="selectColumn"
              @edit="editOffer"
              @duplicate="duplicateOffer"
              @remove="removeOffer"
            />
          </div>
        </div>
        <UAlert
          v-if="loadMoreError"
          color="error"
          variant="subtle"
          role="alert"
          orientation="horizontal"
          :title="loadMoreError"
        >
          <template #actions>
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              size="sm"
              class="rounded-full"
              :disabled="loadingMore"
              label="Erneut versuchen"
              @click="loadMore"
            />
          </template>
        </UAlert>
        <AsyncState v-if="loadingMore" state="loading" variant="rows" :count="2" />
        <InfiniteSentinel v-if="hasMore && !loadingMore && !loadMoreError" @visible="loadMore" />
      </template>
    </section>
    <JobWithdrawals
      v-if="requests"
      :items="requests.items"
      :limited="requests.limited"
      :busy="busy"
      :failed="decisionFailed"
      @decide="decide"
      @reload="openRequests"
      @close="requests = undefined"
    />
    <JobMoveInspector
      :draft="draft"
      :busy="busy"
      :failed="failed"
      @close="draft = undefined"
      @reload="reloadBoard"
      @confirm="confirm"
    />
    <JobDirectEditDialog
      v-if="editTarget"
      :open="!!editTarget"
      :job-id="editTarget.id"
      :job-title="editTarget.title"
      @update:open="!$event && (editTarget = undefined)"
      @saved="onCardEdited"
    />
    <PermanentDeletionDialog
      v-if="deleteTarget && deletionCtx"
      :open="!!deleteTarget"
      :ctx="deletionCtx"
      kind="job"
      :target-id="deleteTarget.id"
      :target-label="deleteTarget.title || 'Auftrag'"
      @update:open="!$event && (deleteTarget = undefined)"
      @deleted="onSingleDeleted"
    />
    <JobBoardWorkspaceBulkActionModals
      :bulk-dialog="bulkDialog"
      :bulk-duplicate-open="bulkDuplicateOpen"
      :busy="busy"
      :active-bulk-targets="activeBulkTargets"
      :bulk-skipped-count="bulkSkippedCount"
      :selected-offers="selectedOffers"
      @close-bulk-dialog="bulkDialog = undefined"
      @confirm-bulk-action="executeBulkAction"
      @close-bulk-duplicate="bulkDuplicateOpen = false"
      @confirm-bulk-duplicate="confirmBulkDuplicate"
    />
    <JobBoardWorkspaceBulkDeleteModal
      v-model:ack="bulkDeleteAck"
      v-model:confirm-text="bulkDeleteConfirmText"
      :open="bulkDeleteOpen"
      :busy="busy"
      :loading="bulkDeleteLoading"
      :error="bulkDeleteError"
      :items="bulkDeleteItems"
      :confirmable-count="confirmableJobDeletes.length"
      :can-confirm="canConfirmBulkJobDelete"
      @close="bulkDeleteOpen = false"
      @confirm="executeBulkDeleteJobs"
    />
    <JobCreateModal v-if="createOpen && canCreateJob" v-model:open="createOpen" @created="onJobCreated" />
  </div>
</template>
