<script setup lang="ts">
import { useRoute, useRouter } from '#app'
import { defineAsyncComponent } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import SupportInboxFiltersCard from '~/components/organisms/SupportInboxFiltersCard.vue'
import SupportInboxList from '~/components/organisms/SupportInboxList.vue'
import { useSupportInbox } from '~/composables/support/useSupportInbox'
import { categories, type Desk, type Inbox } from '~/lib/support'

const SupportInboxTriageModal = defineAsyncComponent(
  () => import('~/components/organisms/SupportInboxTriageModal.vue'),
)
const SupportInboxBulkModal = defineAsyncComponent(
  () => import('~/components/organisms/SupportInboxBulkModal.vue'),
)

const props = defineProps<{
  ctx: Desk
  base: string
  initialInbox?: Inbox
  initialQueryKey?: string
}>()

const route = useRoute()
const router = useRouter()

const {
  draft,
  applied,
  categoryFilter,
  priorityFilter,
  assigneeFilter,
  sortBy,
  filterOpen,
  stack,
  data,
  selectedIds,
  error,
  busy,
  triageBusyId,
  triageTarget,
  triageStatus,
  triageReason,
  bulkBusy,
  bulkMessage,
  bulkError,
  bulkMode,
  bulkStatus,
  bulkPriority,
  bulkAssignee,
  bulkReason,
  bulkConfirmDelete,
  canBulkManage,
  canAssignSelf,
  isAssignedToMe,
  summaryPills,
  popoverFilterCount,
  activeFilterChips,
  removeChip,
  statusFilterItems,
  categoryFilterItems,
  priorityFilterItems,
  priorityItems,
  assigneeFilterItems,
  sortFilterItems,
  visibleItems,
  selectedRows,
  allSelected,
  eligibleStatusRows,
  eligibleReopenRows,
  triageStatusItems,
  bulkStatusItems,
  bulkAssigneeItems,
  triageSelectedIsOverride,
  clearSelection,
  toggleSelect,
  selectAll,
  exportCsv,
  exportJson,
  assignToMe,
  changeRowPriority,
  openTriageStatus,
  confirmTriageStatus,
  openBulk,
  confirmBulk,
  load,
  apply,
  reset,
  filtered,
  empty,
} = useSupportInbox(props, {
  initialSearchQuery: typeof route.query.q === 'string' ? route.query.q : '',
  initialStatusQuery: typeof route.query.status === 'string' ? route.query.status : '__unset__',
  replaceQuery: (query) => {
    void router.replace({ path: props.base, query })
  },
})
</script>

<template>
  <PortalDisclosure
    v-if="ctx.staff && ctx.context.report.length"
    trigger-class="py-2.5 text-sm font-medium"
    label="Auswertung nach Kategorie"
  >
    <ul class="grid gap-1 py-1 text-sm">
      <li v-for="row in ctx.context.report" :key="row.category">
        {{ categories[row.category] }} · {{ row.outstanding }} von {{ row.total }} offen
        <span v-if="row.resolution_hours !== null"
          >· Ø {{ row.resolution_hours }} Stunden bis zur Lösung</span
        >
      </li>
    </ul>
  </PortalDisclosure>
  <SupportInboxFiltersCard
    v-model:category-filter="categoryFilter"
    v-model:priority-filter="priorityFilter"
    v-model:assignee-filter="assigneeFilter"
    v-model:sort-by="sortBy"
    v-model:filter-open="filterOpen"
    :staff="ctx.staff"
    :summary-pills="summaryPills"
    :search="draft.search"
    :status="draft.status"
    :popover-filter-count="popoverFilterCount"
    :filtered="filtered"
    :active-filter-chips="activeFilterChips"
    :status-filter-items="statusFilterItems"
    :category-filter-items="categoryFilterItems"
    :priority-filter-items="priorityFilterItems"
    :assignee-filter-items="assigneeFilterItems"
    :sort-filter-items="sortFilterItems"
    :visible-count="visibleItems.length"
    :selected-count="selectedIds.size"
    :all-selected="allSelected"
    :can-bulk-manage="canBulkManage"
    :eligible-reopen-count="eligibleReopenRows.length"
    :busy="busy"
    :bulk-busy="bulkBusy"
    @update:search="draft.search = $event"
    @update:status="draft.status = $event"
    @apply="apply"
    @reset="reset"
    @remove-chip="removeChip"
    @export-csv="exportCsv"
    @export-json="exportJson"
    @refresh="load(stack, true)"
    @select-all="selectAll"
    @clear-selection="clearSelection"
    @open-bulk="openBulk"
  />
  <UAlert v-if="bulkMessage" color="success" variant="subtle" role="status" :title="bulkMessage" />
  <UAlert v-if="bulkError" color="error" variant="subtle" role="alert" :title="bulkError" />
  <AsyncState v-if="error" :state="error" @retry="load(stack, true)" />
  <AsyncState v-else-if="!data" state="loading" variant="rows" :count="5" />
  <div v-else-if="!visibleItems.length" class="grid justify-items-center gap-2">
    <AsyncState state="empty" :message="empty" />
    <UButton
      v-if="filtered"
      type="button"
      color="neutral"
      variant="outline"
      class="rounded-full"
      @click="reset"
      >Filter zurücksetzen</UButton
    >
  </div>
  <SupportInboxList
    v-else
    :ctx="ctx"
    :base="base"
    :applied-search="applied.search"
    :applied-status="applied.status"
    :items="visibleItems"
    :selected-ids="selectedIds"
    :can-bulk-manage="canBulkManage"
    :can-assign-self="canAssignSelf"
    :is-assigned-to-me="isAssignedToMe"
    :priority-items="priorityItems"
    :busy="busy"
    :bulk-busy="bulkBusy"
    :triage-busy-id="triageBusyId"
    @toggle-select="toggleSelect"
    @assign-to-me="assignToMe"
    @change-priority="changeRowPriority"
    @open-triage-status="openTriageStatus"
  />
  <div v-if="data" class="flex flex-wrap items-center gap-2">
    <UButton
      type="button"
      color="neutral"
      variant="outline"
      class="rounded-full"
      :disabled="!stack.length || busy || bulkBusy"
      @click="load(stack.slice(0, -1))"
      >Zurück</UButton
    >
    <UButton
      type="button"
      color="primary"
      variant="soft"
      class="rounded-full"
      :disabled="busy || bulkBusy"
      @click="load(stack, true)"
      >Aktualisieren</UButton
    >
    <UButton
      type="button"
      color="neutral"
      variant="outline"
      class="rounded-full"
      :disabled="!data.next_cursor || busy || bulkBusy"
      @click="data.next_cursor && load([...stack, data.next_cursor])"
      >Weiter</UButton
    >
  </div>
  <SupportInboxTriageModal
    v-if="triageTarget"
    v-model:triage-status="triageStatus"
    v-model:triage-reason="triageReason"
    :target="triageTarget"
    :triage-status-items="triageStatusItems"
    :is-override="triageSelectedIsOverride"
    :busy="Boolean(triageBusyId)"
    @close="triageTarget = undefined"
    @confirm="confirmTriageStatus"
  />
  <SupportInboxBulkModal
    v-if="bulkMode"
    v-model:bulk-status="bulkStatus"
    v-model:bulk-priority="bulkPriority"
    v-model:bulk-assignee="bulkAssignee"
    v-model:bulk-reason="bulkReason"
    v-model:bulk-confirm-delete="bulkConfirmDelete"
    :mode="bulkMode"
    :selected-count="selectedRows.length"
    :eligible-status-count="eligibleStatusRows.length"
    :eligible-reopen-count="eligibleReopenRows.length"
    :bulk-busy="bulkBusy"
    :priority-items="priorityItems"
    :bulk-status-items="bulkStatusItems"
    :bulk-assignee-items="bulkAssigneeItems"
    @close="bulkMode = undefined"
    @confirm="confirmBulk"
  />
</template>
