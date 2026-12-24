<script setup lang="ts">
import { computed, defineAsyncComponent } from 'vue'
const ExchangeReviewSection = defineAsyncComponent(
  () => import('~/components/organisms/ExchangeReviewSection.vue'),
)
const ExchangeImportCard = defineAsyncComponent(() => import('~/components/organisms/ExchangeImportCard.vue'))
const ExchangePreviewDialog = defineAsyncComponent(
  () => import('~/components/organisms/ExchangePreviewDialog.vue'),
)
import { useCourseExchangeImport } from '~/composables/courses/useCourseExchangeImport'
import type { ExchangeContext } from '~/lib/course-exchange'
import type { Access } from '~/lib/exchange-review'

const props = defineProps<{
  access: Access
  initialCompany: string
  makeContext: (signal?: AbortSignal) => ExchangeContext
}>()

const {
  busy,
  issue,
  entries,
  matches,
  company,
  companies,
  actions,
  copies,
  bulkAction,
  bulkAssignee,
  bulkAudience,
  bulkRequiresContract,
  bulkCompany,
  bulkFeedback,
  lecturerSearch,
  lecturerRosterOnly,
  lecturers,
  lecturersByCompany,
  lecturersBusy,
  lecturersLoaded,
  lecturersIssue,
  previewData,
  plan,
  outcomes,
  approved,
  enabledKeys,
  rows,
  locked,
  complete,
  commitCount,
  committing,
  setAction,
  setCopy,
  setRowCompany,
  setRowAssignee,
  setRowAudience,
  setRowRequiresContract,
  setRowMeetingLink,
  applyCompanyToAll,
  applyCompanyToTargets,
  applyCopyToDuplicates,
  applyBulkAudience,
  applyBulkAssignee,
  applyBulkAction,
  searchLecturers,
  openPreview,
  closePreview,
  reset,
  inspect,
  check,
  apply,
} = useCourseExchangeImport({
  access: computed(() => props.access),
  initialCompany: computed(() => props.initialCompany),
  makeContext: (signal) => props.makeContext(signal),
})

const globalCompanyName = computed(
  () => props.access.companies.find((item) => item.id === company.value)?.name ?? null,
)
</script>

<template>
  <div class="grid min-w-0 gap-4">
    <ExchangeImportCard
      v-model:company="company"
      :access="access"
      :locked="locked"
      :busy="busy"
      :issue="issue"
      :entry-count="entries.length"
      :complete="complete"
      :commit-count="commitCount"
      @files="inspect"
      @check="check"
      @reset="reset"
      @apply-company-all="applyCompanyToAll"
    />
    <ExchangeReviewSection
      v-model:approved="approved"
      v-model:bulk-action="bulkAction"
      v-model:bulk-audience="bulkAudience"
      v-model:bulk-requires-contract="bulkRequiresContract"
      v-model:bulk-company="bulkCompany"
      v-model:lecturer-search="lecturerSearch"
      v-model:lecturer-roster-only="lecturerRosterOnly"
      :rows="rows"
      :outcomes="outcomes"
      :staff="access.scope === 'staff'"
      :can-manage-offers="access.offers"
      :company-options="access.companies"
      :company-overrides="companies"
      :global-company-name="globalCompanyName"
      :enabled-keys="enabledKeys"
      :matches="matches"
      :locked="locked"
      :actions="actions"
      :copies="copies"
      :lecturers="lecturers"
      :lecturers-by-company="lecturersByCompany"
      :lecturers-busy="lecturersBusy"
      :lecturers-loaded="lecturersLoaded"
      :lecturers-issue="lecturersIssue"
      :bulk-assignee="bulkAssignee"
      :bulk-feedback="bulkFeedback"
      :show-commit="Boolean(entries.length && matches)"
      :committing="committing"
      :commit-count="commitCount"
      :complete="complete"
      :busy="!!busy"
      :has-plan="plan.length > 0"
      @update-action="setAction"
      @update-copy="setCopy"
      @update-company="setRowCompany"
      @update-assignee="setRowAssignee"
      @update-audience="setRowAudience"
      @update-requires-contract="setRowRequiresContract"
      @update-meeting-link="setRowMeetingLink"
      @update-bulk-assignee="(value) => (bulkAssignee = value)"
      @apply-bulk-assignee="applyBulkAssignee"
      @apply-bulk-action="(targetKeys) => applyBulkAction(bulkAction, targetKeys)"
      @apply-bulk-company="(companyId, targetKeys) => applyCompanyToTargets(companyId, targetKeys)"
      @apply-copy-duplicates="(flag, targetKeys) => applyCopyToDuplicates(flag, targetKeys)"
      @apply-bulk-audience="
        (audience, requiresContract, targetKeys) => applyBulkAudience(audience, requiresContract, targetKeys)
      "
      @search-lecturers="searchLecturers()"
      @preview="openPreview"
      @apply="apply"
      @reset="reset"
    />
    <ExchangePreviewDialog
      v-if="previewData"
      :open="true"
      :preview="previewData"
      @update:open="(open) => !open && closePreview()"
    />
  </div>
</template>
