<script setup lang="ts">
import { computed, defineAsyncComponent, onScopeDispose, ref, watch } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import PortalToggleGroup from '~/components/atoms/PortalToggleGroup.vue'
import OrdersWorkspaceDetailModal from '~/components/organisms/OrdersWorkspaceDetailModal.vue'
import OrdersWorkspaceListCard from '~/components/organisms/OrdersWorkspaceListCard.vue'
import OrdersWorkspaceSubstitutionModals from '~/components/organisms/OrdersWorkspaceSubstitutionModals.vue'
import { useOrdersWorkspaceController } from '~/composables/orders/useOrdersWorkspace'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { readJob } from '~/lib/jobs'
import { validZone } from '../../../shared/courses/dates'

const InternalCoursePricesCard = defineAsyncComponent(
  () => import('~/components/templates/InternalCoursePricesCard.vue'),
)
const JobSubstitutionsCard = defineAsyncComponent(
  () => import('~/components/organisms/JobSubstitutionsCard.vue'),
)
const AssignmentCompensation = defineAsyncComponent(
  () => import('~/components/templates/AssignmentCompensation.vue'),
)
const JobDirectEditDialog = defineAsyncComponent(
  () => import('~/components/templates/JobDirectEditDialog.vue'),
)
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)
const JobLinks = defineAsyncComponent(() => import('~/components/templates/JobLinks.vue'))
const JobSickDay = defineAsyncComponent(() => import('~/components/templates/JobSickDay.vue'))

const {
  capabilities,
  permissions,
  localZone,
  sickDayNotice,
  pricesNotice,
  substitutionsOpen,
  substitutions,
  substitutionsState,
  substitutionsLoaded,
  pendingSubstitutionsCount,
  substitutionActingId,
  substitutionNotice,
  substitutionError,
  csvBusy,
  csvNotice,
  icsBusy,
  acceptTarget,
  acceptTerms,
  proposeOpen,
  proposeSearch,
  proposeCandidates,
  proposeCandidatesLoading,
  proposeCandidatesSearched,
  proposeSelectedUserId,
  proposeReason,
  proposeBusy,
  proposeError,
  loadSubstitutions,
  directEditTarget,
  deleteTarget,
  hasJobDeleteAccess,
  deletionCtx,
  openDirectEdit,
  openDeleteOrder,
  onDirectEditSaved,
  onOrderDeleted,
  orderView,
  allHasMore,
  loadingMore,
  loadMoreError,
  loadMoreOrders,
  boardLecturers,
  lecturerFilter,
  month,
  monthLabel,
  query,
  rows,
  selected,
  selectedJobDetail,
  selectedCourseRunId,
  historyOpen,
  historyPage,
  historyRows,
  historyMore,
  historyStatus,
  historyRetry,
  allocation,
  activity,
  withdrawalError,
  receipt,
  files,
  refresh,
  retry,
  status,
  refreshing,
  listError,
  detailError,
  fileError,
  pending,
  failed,
  canManageJobs,
  currentUserId,
  choose,
  upcoming,
  move,
  withdraw,
  download,
  sortBy,
  selectMode,
  selectedOrderIds,
  sortedOrders,
  toggleOrderSelect,
  selectAllOrders,
  clearOrderSelection,
  activeOrderFilters,
  resetOrderFilters,
  orderViewItems,
  handleOrderViewChange,
  lecturerFilterItems,
  sortByItems,
  onSortByChange,
  moreActionItems,
  canProposeSubstitution,
  released,
  exportOrdersIcs,
  exportOrdersCsv,
  openAcceptDialog,
  respondSubstitution,
  openProposeDialog,
  searchCandidates,
  submitProposal,
} = useOrdersWorkspaceController()

const portal = usePortal()
const { session } = usePortalAuth()
const allocationJobZone = ref('')
let zoneAbort: AbortController | undefined
onScopeDispose(() => zoneAbort?.abort())

watch(
  [
    () => allocation.value?.job_id,
    () => selectedJobDetail.value?.id,
    () => selectedJobDetail.value?.time_zone,
    () => session.value?.user.id,
  ],
  async ([jobId, detailId, detailZone]) => {
    zoneAbort?.abort()
    zoneAbort = undefined
    allocationJobZone.value = ''
    if (!jobId) return
    if (detailId === jobId && detailZone && validZone(detailZone)) {
      allocationJobZone.value = detailZone
      return
    }
    if (!portal || !session.value) return
    const ctrl = new AbortController()
    zoneAbort = ctrl
    try {
      const detail = await readJob(portal, session.value, jobId, ctrl.signal)
      if (!ctrl.signal.aborted && allocation.value?.job_id === jobId) {
        allocationJobZone.value = validZone(detail.time_zone) ? detail.time_zone : ''
      }
    } catch {
      if (!ctrl.signal.aborted && allocation.value?.job_id === jobId) {
        allocationJobZone.value = ''
      }
    } finally {
      if (zoneAbort === ctrl) zoneAbort = undefined
    }
  },
  { immediate: true },
)

const activeSickDayZone = computed(() => {
  if (allocationJobZone.value && validZone(allocationJobZone.value)) return allocationJobZone.value
  const jobId = allocation.value?.job_id
  const detailZone = selectedJobDetail.value?.id === jobId ? selectedJobDetail.value?.time_zone : undefined
  if (detailZone && validZone(detailZone)) return detailZone
  return localZone || 'UTC'
})
</script>

<template>
  <div class="flex items-start gap-5">
    <div class="grid min-w-0 flex-1 gap-4">
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          v-if="canManageJobs"
          to="/job-board"
          color="neutral"
          variant="outline"
          class="rounded-full border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20"
        >
          Auftragsverwaltung
        </UButton>
        <UButton
          v-else
          to="/changes"
          color="neutral"
          variant="outline"
          icon="i-lucide-arrow-left-right"
          class="rounded-full border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20"
        >
          Auftragsänderungen
        </UButton>
        <UDropdownMenu :items="moreActionItems" :content="{ align: 'start' }">
          <UButton
            color="neutral"
            variant="outline"
            trailing-icon="i-lucide-chevron-down"
            class="rounded-full"
            aria-label="Weitere Aktionen"
          >
            Weitere Aktionen
          </UButton>
        </UDropdownMenu>
      </div>
      <PortalToggleGroup
        v-if="canManageJobs"
        :model-value="orderView"
        :items="orderViewItems"
        label="Auftragsansicht"
        class="w-full max-w-md"
        @update:model-value="handleOrderViewChange"
      />
      <UAlert
        v-if="pricesNotice"
        color="success"
        variant="subtle"
        role="status"
        :description="pricesNotice"
      />
      <InternalCoursePricesCard
        v-if="currentUserId && permissions.includes('finance.manage')"
        @saved="(count) => (pricesNotice = `${count} Kundenpreise wurden gespeichert.`)"
      />
      <PortalDisclosure v-model:open="substitutionsOpen" class="rounded-2xl">
        <template #summary>
          <span class="flex items-center gap-2">
            <span>Vertretungen</span>
            <UBadge
              v-if="pendingSubstitutionsCount > 0"
              color="warning"
              variant="subtle"
              class="tabular-nums"
            >
              {{ pendingSubstitutionsCount }} offen
            </UBadge>
          </span>
        </template>
        <JobSubstitutionsCard
          v-if="substitutionsOpen"
          :items="substitutions"
          :state="substitutionsState"
          :loaded="substitutionsLoaded"
          :busy="substitutionsState === 'loading' || !!substitutionActingId"
          :acting-id="substitutionActingId"
          :notice="substitutionNotice"
          :error="substitutionError"
          :can-propose="canProposeSubstitution"
          @refresh="loadSubstitutions"
          @retry="loadSubstitutions"
          @propose="openProposeDialog"
          @accept="openAcceptDialog"
          @decline="(item) => respondSubstitution(item, 'decline')"
          @withdraw="(item) => respondSubstitution(item, 'withdraw')"
        />
      </PortalDisclosure>
      <OrdersWorkspaceListCard
        v-model:query="query"
        v-model:select-mode="selectMode"
        :order-view="orderView"
        :receipt="receipt"
        :month="month"
        :month-label="monthLabel"
        :show-limit-notice="!month && rows.length === 100"
        :has-board-lecturers="boardLecturers.length > 0"
        :lecturer-filter="lecturerFilter"
        :lecturer-filter-items="lecturerFilterItems"
        :sort-by="sortBy"
        :sort-by-items="sortByItems"
        :refreshing="refreshing"
        :sorted-orders="sortedOrders"
        :selected-order-ids="selectedOrderIds"
        :csv-busy="csvBusy"
        :ics-busy="icsBusy"
        :active-order-filters="activeOrderFilters"
        :csv-notice="csvNotice"
        :list-error="listError"
        :status="status"
        :selected-id="selected?.id"
        :can-manage-jobs="canManageJobs"
        :has-job-delete-access="hasJobDeleteAccess"
        :all-has-more="allHasMore"
        :loading-more="loadingMore"
        :load-more-error="loadMoreError"
        :history-open="historyOpen"
        :history-status="historyStatus"
        :history-rows="historyRows"
        :history-page="historyPage"
        :history-more="historyMore"
        @refresh="refresh++"
        @upcoming="upcoming"
        @move="move"
        @update:lecturer-filter="lecturerFilter = $event"
        @update:sort-by="onSortByChange"
        @select-all="selectAllOrders"
        @clear-selection="clearOrderSelection"
        @export-csv="exportOrdersCsv"
        @export-ics="exportOrdersIcs"
        @reset-filters="resetOrderFilters"
        @toggle-select="toggleOrderSelect"
        @choose="choose"
        @edit="openDirectEdit"
        @delete="openDeleteOrder"
        @load-more="loadMoreOrders"
        @history-toggle="historyOpen = !historyOpen"
        @history-retry="historyRetry++"
        @history-page-change="historyPage += $event"
      />
    </div>

    <OrdersWorkspaceDetailModal
      :selected="selected"
      :detail-error="detailError"
      :allocation="allocation"
      :selected-job-detail="selectedJobDetail"
      :selected-course-run-id="selectedCourseRunId"
      :activity="activity"
      :withdrawal-error="withdrawalError"
      :files="files"
      :file-error="fileError"
      :pending="pending"
      :failed="failed"
      :sick-day-notice="sickDayNotice"
      :can-manage-jobs="canManageJobs"
      :can-propose-substitution="canProposeSubstitution"
      :current-user-id="currentUserId"
      @close="choose()"
      @retry="retry++"
      @download="download"
      @open-direct-edit="openDirectEdit"
      @open-propose="openProposeDialog"
      @withdraw="withdraw"
    >
      <template #allocation-links="{ jobId }">
        <JobLinks :job="jobId" :lms="capabilities?.lms === true" />
      </template>
      <template #allocation-sick-day="{ allocation: current }">
        <JobSickDay :assignment="current" :zone="activeSickDayZone" @released="released" />
      </template>
      <template #allocation-compensation="{ allocation: current }">
        <AssignmentCompensation :key="current.id" :claim="current.id" />
      </template>
      <template #detail-links="{ jobId }">
        <JobLinks :job="jobId" :lms="capabilities?.lms === true" />
      </template>
    </OrdersWorkspaceDetailModal>

    <JobDirectEditDialog
      v-if="canManageJobs && directEditTarget"
      :open="true"
      :job-id="directEditTarget.id"
      :job-title="directEditTarget.title"
      @update:open="
        (open) => {
          if (!open) directEditTarget = undefined
        }
      "
      @saved="onDirectEditSaved"
    />
    <PermanentDeletionDialog
      v-if="canManageJobs && hasJobDeleteAccess && deleteTarget && deletionCtx"
      :open="true"
      :ctx="deletionCtx"
      kind="job"
      :target-id="deleteTarget.id"
      :target-label="deleteTarget.title || 'Auftrag'"
      @update:open="
        (open) => {
          if (!open) deleteTarget = undefined
        }
      "
      @deleted="onOrderDeleted"
    />

    <OrdersWorkspaceSubstitutionModals
      v-model:accept-terms="acceptTerms"
      v-model:propose-search="proposeSearch"
      v-model:propose-selected-user-id="proposeSelectedUserId"
      v-model:propose-reason="proposeReason"
      :accept-target="acceptTarget"
      :substitution-acting-id="substitutionActingId"
      :propose-open="proposeOpen"
      :propose-candidates="proposeCandidates"
      :propose-candidates-loading="proposeCandidatesLoading"
      :propose-candidates-searched="proposeCandidatesSearched"
      :propose-busy="proposeBusy"
      :propose-error="proposeError"
      :selected-title="selected?.title"
      @close-accept="acceptTarget = undefined"
      @confirm-accept="(item, accepted) => respondSubstitution(item, 'accept', accepted)"
      @close-propose="proposeOpen = false"
      @search-candidates="searchCandidates"
      @submit-proposal="submitProposal"
    />
  </div>
</template>
