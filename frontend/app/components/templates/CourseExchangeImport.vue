<script setup lang="ts">
import { computed, defineAsyncComponent, ref } from 'vue'
const ExchangeReviewSection = defineAsyncComponent(
  () => import('~/components/organisms/ExchangeReviewSection.vue'),
)
const ExchangeImportCard = defineAsyncComponent(() => import('~/components/organisms/ExchangeImportCard.vue'))
const ExchangePreviewDialog = defineAsyncComponent(
  () => import('~/components/organisms/ExchangePreviewDialog.vue'),
)
import { useCourseExchangeImport } from '~/composables/courses/useCourseExchangeImport'
import type { ExchangeContext } from '~/lib/course-exchange'
import type { Access, ExchangeMeetingDraft } from '~/lib/exchange-review'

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

const localBulkFeedback = ref('')
const effectiveBulkFeedback = computed(() => localBulkFeedback.value || bulkFeedback.value)

function handleApplyBulkMeetingLink(draft: ExchangeMeetingDraft, targetKeys?: ReadonlySet<string>) {
  if (locked.value) return
  let applied = 0
  for (const row of rows.value) {
    if (targetKeys && targetKeys.size > 0 && !targetKeys.has(row.key)) continue
    if (!enabledKeys.value.has(row.key) || outcomes.value[row.key]?.status === 'imported') continue
    if (!row.needsMeeting) continue
    setRowMeetingLink(row.key, draft)
    applied++
  }
  localBulkFeedback.value =
    applied === 0
      ? 'Keine passenden Online-Kurse für den Meeting-Link gefunden.'
      : draft.companyPlatform
        ? `${applied} ${applied === 1 ? 'Kurs' : 'Kurse'} auf Firmenplattform gesetzt.`
        : `Meeting-Link für ${applied} ${applied === 1 ? 'Kurs' : 'Kurse'} übernommen.`
}

function handleApplyBulkAssigneeAndAssign(targetKeys?: ReadonlySet<string>) {
  if (locked.value || !bulkAssignee.value) return
  localBulkFeedback.value = ''
  applyBulkAssignee(targetKeys)
  applyBulkAction('assign', targetKeys)
}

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
      :bulk-feedback="effectiveBulkFeedback"
      :show-commit="Boolean(entries.length && matches)"
      :committing="committing"
      :commit-count="commitCount"
      :complete="complete"
      :busy="!!busy"
      :has-plan="plan.length > 0"
      @update-action="
        (key, value) => {
          localBulkFeedback = ''
          setAction(key, value)
        }
      "
      @update-copy="setCopy"
      @update-company="setRowCompany"
      @update-assignee="setRowAssignee"
      @update-audience="setRowAudience"
      @update-requires-contract="setRowRequiresContract"
      @update-meeting-link="
        (key, value) => {
          localBulkFeedback = ''
          setRowMeetingLink(key, value)
        }
      "
      @update-bulk-assignee="(value) => (bulkAssignee = value)"
      @apply-bulk-assignee="
        (targetKeys) => {
          localBulkFeedback = ''
          applyBulkAssignee(targetKeys)
        }
      "
      @apply-bulk-assignee-and-assign="handleApplyBulkAssigneeAndAssign"
      @apply-bulk-meeting-link="handleApplyBulkMeetingLink"
      @apply-bulk-action="
        (targetKeys) => {
          localBulkFeedback = ''
          applyBulkAction(bulkAction, targetKeys)
        }
      "
      @apply-copy-duplicates="
        (flag, targetKeys) => {
          localBulkFeedback = ''
          applyCopyToDuplicates(flag, targetKeys)
        }
      "
      @apply-bulk-audience="
        (audience, requiresContract, targetKeys) => {
          localBulkFeedback = ''
          applyBulkAudience(audience, requiresContract, targetKeys)
        }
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
