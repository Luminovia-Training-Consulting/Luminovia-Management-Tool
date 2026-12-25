<script setup lang="ts">
import { computed, ref } from 'vue'
import ExchangeCommitCard from '~/components/molecules/ExchangeCommitCard.vue'
import ExchangeReviewSummaryCard from '~/components/molecules/ExchangeReviewSummaryCard.vue'
import ExchangeEntry from '~/components/organisms/ExchangeEntry.vue'
import ExchangeReviewBulkCard from '~/components/organisms/ExchangeReviewBulkCard.vue'
import { statusFilterItems, useExchangeReviewFilters } from '~/composables/courses/useExchangeReviewFilters'
import type { ExchangeLecturerCandidate } from '~/lib/course-exchange'
import type { ExchangeDiagnostic } from '~/lib/exchange-errors'
import type {
  Destination,
  ExchangeAction,
  ExchangeAssignee,
  ExchangeAudience,
  ExchangeMeetingDraft,
  ReviewRow,
  RowState,
} from '~/lib/exchange-review'
import type { CourseJsonExistingMatch } from '../../../shared/courses/course-json-batch-existing'

const props = defineProps<{
  rows: ReviewRow[]
  outcomes: Record<string, RowState>
  staff: boolean
  canManageOffers: boolean
  companyOptions: Destination[]
  companyOverrides: Record<string, string>
  globalCompanyName: string | null
  enabledKeys: Set<string>
  matches: Record<string, CourseJsonExistingMatch[]> | null
  locked: boolean
  actions: Record<string, string>
  copies: Record<string, boolean>
  lecturers: ExchangeLecturerCandidate[]
  lecturersByCompany?: Record<string, ExchangeLecturerCandidate[]>
  lecturersBusy: boolean
  lecturersLoaded: boolean
  lecturersIssue?: ExchangeDiagnostic
  bulkAssignee: ExchangeAssignee | null
  bulkFeedback: string
  showCommit: boolean
  committing: boolean
  commitCount: number
  complete?: number
  busy: boolean
  hasPlan: boolean
}>()

const approved = defineModel<boolean>('approved', { required: true })
const bulkAction = defineModel<ExchangeAction>('bulkAction', { required: true })
const bulkAudience = defineModel<ExchangeAudience>('bulkAudience', { required: true })
const bulkRequiresContract = defineModel<boolean>('bulkRequiresContract', { required: true })
const lecturerSearch = defineModel<string>('lecturerSearch', { required: true })
const lecturerRosterOnly = defineModel<boolean>('lecturerRosterOnly', { required: true })

const emit = defineEmits<{
  updateAction: [key: string, value: string]
  updateCopy: [key: string, value: boolean]
  updateCompany: [key: string, value: string]
  updateAssignee: [key: string, value: ExchangeAssignee | null]
  updateAudience: [key: string, value: ExchangeAudience]
  updateRequiresContract: [key: string, value: boolean]
  updateMeetingLink: [key: string, value: ExchangeMeetingDraft]
  updateBulkAssignee: [value: ExchangeAssignee | null]
  applyBulkAssignee: [targetKeys?: ReadonlySet<string>]
  applyBulkAssigneeAndAssign: [targetKeys?: ReadonlySet<string>]
  applyBulkMeetingLink: [draft: ExchangeMeetingDraft, targetKeys?: ReadonlySet<string>]
  applyBulkAction: [targetKeys?: ReadonlySet<string>]
  applyCopyDuplicates: [copyFlag: boolean, targetKeys?: ReadonlySet<string>]
  applyBulkAudience: [audience: ExchangeAudience, requiresContract: boolean, targetKeys?: ReadonlySet<string>]
  searchLecturers: []
  preview: [key: string]
  apply: []
  reset: []
}>()

const bulkOpen = ref(false)
const bulkMeetingUrl = ref('')
const bulkCompanyPlatform = ref(false)

const {
  reviewSearch,
  statusFilter,
  selectedKeys,
  selectedSet,
  localFeedback,
  activeFilterChips,
  kpis,
  filteredRows,
  removeFilterChip,
  onStatusFilterChange,
  toggleRowSelection,
  selectAllVisible,
  clearSelection,
  resetReviewFilters,
  currentTargetKeys,
  exportReviewCsv,
} = useExchangeReviewFilters({
  getRows: () => props.rows,
  getOutcomes: () => props.outcomes,
  getEnabledKeys: () => props.enabledKeys,
  getActions: () => props.actions,
  getGlobalCompanyName: () => props.globalCompanyName,
})

const hasEnabledRows = computed(() =>
  props.rows.some((row) => props.enabledKeys.has(row.key) && props.outcomes[row.key]?.status !== 'imported'),
)
const hasAssignableRows = computed(() =>
  props.rows.some(
    (row) =>
      props.enabledKeys.has(row.key) && props.outcomes[row.key]?.status !== 'imported' && row.canAssign,
  ),
)
const hasAudienceEditableRows = computed(() =>
  props.rows.some(
    (row) =>
      props.enabledKeys.has(row.key) &&
      props.outcomes[row.key]?.status !== 'imported' &&
      row.canChangeAudience,
  ),
)
const duplicateCount = computed(
  () =>
    props.rows.filter(
      (row) =>
        props.enabledKeys.has(row.key) &&
        props.outcomes[row.key]?.status !== 'imported' &&
        (row.matches.length > 0 || Boolean(row.parallel)) &&
        (!selectedKeys.value.length || selectedSet.value.has(row.key)),
    ).length,
)
const hasMeetingRows = computed(() =>
  props.rows.some(
    (row) =>
      props.enabledKeys.has(row.key) &&
      props.outcomes[row.key]?.status !== 'imported' &&
      Boolean(row.needsMeeting),
  ),
)
const activeFeedback = computed(() => localFeedback.value || props.bulkFeedback)

function lecturersForRow(row: ReviewRow): ExchangeLecturerCandidate[] {
  if (lecturerRosterOnly.value && row.companyId && props.lecturersByCompany?.[row.companyId]) {
    return props.lecturersByCompany[row.companyId]!
  }
  return props.lecturers
}

function runBulkAssignee() {
  if (!props.bulkAssignee) return
  localFeedback.value = ''
  emit('applyBulkAssignee', currentTargetKeys())
}

function runBulkAssigneeAndAssign() {
  if (!props.bulkAssignee) return
  localFeedback.value = ''
  emit('applyBulkAssigneeAndAssign', currentTargetKeys())
}

function runBulkMeetingLink(draft: ExchangeMeetingDraft) {
  localFeedback.value = ''
  emit('applyBulkMeetingLink', draft, currentTargetKeys())
}

function runBulkAction() {
  localFeedback.value = ''
  emit('applyBulkAction', currentTargetKeys())
}

function runBulkCopyDuplicates() {
  localFeedback.value = ''
  emit('applyCopyDuplicates', true, currentTargetKeys())
}

function runBulkAudience(audience: ExchangeAudience, requiresContract: boolean) {
  localFeedback.value = ''
  emit('applyBulkAudience', audience, requiresContract, currentTargetKeys())
}
</script>

<template>
  <ExchangeReviewSummaryCard
    v-if="rows.length"
    v-model:search="reviewSearch"
    :kpis="kpis"
    :selected-count="selectedKeys.length"
    :filtered-count="filteredRows.length"
    :status-filter="statusFilter"
    :status-filter-items="statusFilterItems"
    :active-filter-chips="activeFilterChips"
    @status-filter-change="onStatusFilterChange"
    @export-csv="exportReviewCsv"
    @remove-chip="removeFilterChip"
    @reset-filters="resetReviewFilters"
  />

  <ExchangeReviewBulkCard
    v-if="staff && matches !== null && hasEnabledRows && !locked"
    v-model:bulk-open="bulkOpen"
    v-model:bulk-meeting-url="bulkMeetingUrl"
    v-model:bulk-company-platform="bulkCompanyPlatform"
    v-model:bulk-action="bulkAction"
    v-model:bulk-audience="bulkAudience"
    v-model:bulk-requires-contract="bulkRequiresContract"
    v-model:lecturer-search="lecturerSearch"
    v-model:lecturer-roster-only="lecturerRosterOnly"
    :selected-count="selectedKeys.length"
    :enabled-count="enabledKeys.size"
    :duplicate-count="duplicateCount"
    :has-meeting-rows="hasMeetingRows"
    :can-manage-offers="canManageOffers"
    :has-audience-editable-rows="hasAudienceEditableRows"
    :has-assignable-rows="hasAssignableRows"
    :lecturers="lecturers"
    :lecturers-busy="lecturersBusy"
    :lecturers-loaded="lecturersLoaded"
    :lecturers-issue="lecturersIssue"
    :bulk-assignee="bulkAssignee"
    :active-feedback="activeFeedback"
    @select-all-visible="selectAllVisible"
    @clear-selection="clearSelection"
    @update-bulk-assignee="emit('updateBulkAssignee', $event)"
    @apply-bulk-assignee="runBulkAssignee"
    @apply-bulk-assignee-and-assign="runBulkAssigneeAndAssign"
    @apply-bulk-meeting-link="runBulkMeetingLink"
    @apply-bulk-action="runBulkAction"
    @apply-copy-duplicates="runBulkCopyDuplicates"
    @apply-bulk-audience="runBulkAudience"
    @search-lecturers="emit('searchLecturers')"
  />

  <div v-for="row in filteredRows" :key="row.key" class="flex min-w-0 items-start gap-2">
    <UCheckbox
      v-if="
        staff &&
        matches !== null &&
        enabledKeys.has(row.key) &&
        outcomes[row.key]?.status !== 'imported' &&
        !locked
      "
      class="mt-3 shrink-0"
      :model-value="selectedSet.has(row.key)"
      :aria-label="row.title + ' für Stapelaktion auswählen'"
      @update:model-value="toggleRowSelection(row.key, $event === true)"
    />
    <div class="min-w-0 flex-1">
      <ExchangeEntry
        :row="row"
        :state="outcomes[row.key]"
        :staff="staff"
        :enabled="enabledKeys.has(row.key) && outcomes[row.key]?.status !== 'imported'"
        :reviewed="matches !== null"
        :locked="locked || outcomes[row.key]?.status === 'imported'"
        :company-options="companyOptions"
        :company-override="companyOverrides[row.key] ?? ''"
        :global-company-name="globalCompanyName"
        :lecturers="lecturersForRow(row)"
        :lecturers-busy="lecturersBusy"
        :lecturers-loaded="lecturersLoaded"
        :action="actions[row.key] ?? 'skip'"
        :copy="copies[row.key] ?? false"
        @update:action="$emit('updateAction', row.key, $event)"
        @update:copy="$emit('updateCopy', row.key, $event)"
        @update:company-override="$emit('updateCompany', row.key, $event)"
        @update:assignee="$emit('updateAssignee', row.key, $event)"
        @update:audience="$emit('updateAudience', row.key, $event)"
        @update:requires-contract="$emit('updateRequiresContract', row.key, $event)"
        @update:meeting-link="$emit('updateMeetingLink', row.key, $event)"
        @load-lecturers="$emit('searchLecturers')"
        @preview="$emit('preview', $event)"
      />
    </div>
  </div>
  <ExchangeCommitCard
    v-if="showCommit"
    v-model:approved="approved"
    :committing="committing"
    :commit-count="commitCount"
    :complete="complete"
    :busy="busy"
    :has-plan="hasPlan"
    @apply="$emit('apply')"
    @reset="$emit('reset')"
  />
</template>
