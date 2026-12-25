<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
import CompanyRosterBlocksSection from '~/components/organisms/CompanyRosterBlocksSection.vue'
import CompanyRosterPoolSection from '~/components/organisms/CompanyRosterPoolSection.vue'
import { useCompanyRoster } from '~/composables/company/useCompanyRoster'
import type { ActiveCompany, CompanyContext } from '~/lib/company-directory'

const CompanyRosterConfirmModals = defineAsyncComponent(
  () => import('~/components/organisms/CompanyRosterConfirmModals.vue'),
)

const props = withDefaults(
  defineProps<{
    ctx: CompanyContext
    company: ActiveCompany
    autoLoadBlocks?: boolean
    autoLoadRoster?: boolean
    embedded?: boolean
  }>(),
  { autoLoadBlocks: true, autoLoadRoster: true, embedded: false },
)

const {
  roster,
  list,
  selected,
  candidate,
  selectedCandidateIds,
  poolSearch,
  selectedMemberIds,
  confirmBulkRemovePool,
  search,
  statusFilter,
  selectedIds,
  confirmBulk,
  pending,
  busy,
  notice,
  noticeTone,
  copiedKey,
  copyLecturerId,
  filteredMembers,
  filteredCandidates,
  toggleCandidateSelect,
  selectAllCandidates,
  clearCandidateSelection,
  toggleMemberSelect,
  selectAllMembers,
  clearMemberSelection,
  exportPoolCsv,
  exportPoolJson,
  memberIds,
  filterItems,
  onFilterChange,
  visibleRows,
  exportBlocksCsv,
  exportBlocksJson,
  toggleSelect,
  selectAllVisible,
  clearSelection,
  request,
  loadRoster,
  loadList,
  assign,
  runBulkAddPool,
  runBulkRemovePool,
  toggle,
  runBulkRestriction,
  candidateItems,
} = useCompanyRoster(props)
</script>

<template>
  <section class="grid min-w-0 gap-4 text-sm" :class="embedded ? '' : 'border-t border-hairline/80 pt-3'">
    <CompanyRosterPoolSection
      v-model:pool-search="poolSearch"
      v-model:candidate="candidate"
      v-model:pending="pending"
      :company="company"
      :roster="roster"
      :candidate-items="candidateItems"
      :filtered-members="filteredMembers"
      :filtered-candidates="filteredCandidates"
      :selected-member-ids="selectedMemberIds"
      :selected-candidate-ids="selectedCandidateIds"
      :busy="busy"
      :copied-key="copiedKey"
      @reload="request(loadRoster)"
      @export-csv="exportPoolCsv"
      @export-json="exportPoolJson"
      @select-all-members="selectAllMembers"
      @clear-members="clearMemberSelection"
      @request-bulk-remove="confirmBulkRemovePool = true"
      @toggle-member="toggleMemberSelect"
      @copy-id="copyLecturerId"
      @assign="assign"
      @select-all-candidates="selectAllCandidates"
      @clear-candidates="clearCandidateSelection"
      @toggle-candidate="toggleCandidateSelect"
      @bulk-add-pool="runBulkAddPool"
    />

    <CompanyRosterBlocksSection
      v-model:search="search"
      v-model:selected="selected"
      :list="list"
      :visible-rows="visibleRows"
      :member-ids="memberIds"
      :status-filter="statusFilter"
      :filter-items="filterItems"
      :selected-ids="selectedIds"
      :busy="busy"
      :copied-key="copiedKey"
      @filter-change="onFilterChange"
      @reload="request(loadList)"
      @export-csv="exportBlocksCsv"
      @export-json="exportBlocksJson"
      @select-all="selectAllVisible"
      @clear="clearSelection"
      @bulk-action="confirmBulk = $event"
      @toggle-select="toggleSelect"
      @copy-id="copyLecturerId"
      @confirm-toggle="toggle"
    />

    <UAlert
      v-if="notice"
      :color="noticeTone === 'destructive' ? 'error' : noticeTone"
      variant="subtle"
      :role="noticeTone === 'destructive' ? 'alert' : 'status'"
      :description="notice"
    />

    <CompanyRosterConfirmModals
      v-if="confirmBulkRemovePool || confirmBulk"
      :company-name="company.name"
      :confirm-bulk-remove-pool="confirmBulkRemovePool"
      :selected-member-count="selectedMemberIds.length"
      :confirm-bulk="confirmBulk"
      :selected-block-count="selectedIds.length"
      :busy="busy"
      @close-remove-pool="confirmBulkRemovePool = false"
      @confirm-remove-pool="runBulkRemovePool"
      @close-bulk-restriction="confirmBulk = null"
      @confirm-bulk-restriction="runBulkRestriction"
    />
  </section>
</template>
