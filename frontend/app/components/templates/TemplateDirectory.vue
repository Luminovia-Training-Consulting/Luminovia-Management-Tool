<script setup lang="ts">
import { useRoute } from '#app'
import { defineAsyncComponent, ref, watch } from 'vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import TemplateRemovalNotices from '~/components/molecules/TemplateRemovalNotices.vue'
import TemplateDirectoryArchiveModal from '~/components/organisms/TemplateDirectoryArchiveModal.vue'
import TemplateDirectoryBulkDeleteModal from '~/components/organisms/TemplateDirectoryBulkDeleteModal.vue'
import TemplateDirectoryBulkSection from '~/components/organisms/TemplateDirectoryBulkSection.vue'
import TemplateDirectoryDuplicateModal from '~/components/organisms/TemplateDirectoryDuplicateModal.vue'
import TemplateDirectoryFilters from '~/components/organisms/TemplateDirectoryFilters.vue'
import TemplateDirectoryList from '~/components/organisms/TemplateDirectoryList.vue'
import { useTemplateDirectory } from '~/composables/templates/useTemplateDirectory'
import { jobId } from '~/lib/jobs'

const TemplateDirectoryInspector = defineAsyncComponent(
  () => import('~/components/templates/TemplateDirectoryInspector.vue'),
)

const route = useRoute()

const {
  actorId,
  canPlan,
  canManage,
  canBulkManage,
  roles,
  editor,
  search,
  rows,
  more,
  loading,
  refreshing,
  exporting,
  listFailure,
  selected,
  pending,
  uncertain,
  reviewing,
  checking,
  saving,
  duplicating,
  acknowledged,
  confirmation,
  plan,
  linked,
  reviewError,
  operationError,
  success,
  accessError,
  retry,
  owners,
  visible,
  canShowActions,
  saved,
  cancelReview,
  select,
  load,
  removable,
  preview,
  confirm,
  execute,
  statusFilter,
  examFilter,
  ownerFilter,
  sortBy,
  filterPresets,
  saveCurrentPreset,
  applyPreset,
  removePreset,
  ownerOptions,
  hasPlatformTemplates,
  filteredListItems,
  filteredVisible,
  activeFilters,
  clearFilter,
  resetAllFilters,
  duplicateTarget,
  openDuplicate,
  closeDuplicate,
  submitDuplicate,
  archiveConfirm,
  openArchiveConfirm,
  closeArchiveConfirm,
  confirmArchiveAction,
  exportTemplatesCsv,
  canBulkSelect,
  bulkMode,
  selectedIds,
  bulkDialogOpen,
  bulkLoading,
  bulkItems,
  bulkNotice,
  selectedActiveTemplates,
  selectedArchivedTemplates,
  selectedRemovableTargets,
  showBulkBar,
  openEdit,
  toggleSelect,
  selectAllVisible,
  clearSelection,
  exitBulkMode,
  closeBulkDelete,
  executeBulkDelete,
  handleBulkMenu,
} = useTemplateDirectory(() => (typeof route.query.search === 'string' ? route.query.search : ''))

// --- Deep-link ?template=<uuid> (loads subsequent pages when template sits on page 2+) ---
const templateLinkNotice = ref('')
let appliedTemplateLink = ''
let deepLinkTarget = ''
let deepLinkPages = 0
let lastDeepLinkRowCount = -1
const maxDeepLinkPages = 20

watch(
  [() => jobId(route.query.template), rows, more, loading, refreshing, listFailure],
  ([targetId, loadedRows, hasMore, isLoading, isRefreshing, failure]) => {
    if (!targetId) {
      appliedTemplateLink = ''
      deepLinkTarget = ''
      deepLinkPages = 0
      lastDeepLinkRowCount = -1
      templateLinkNotice.value = ''
      return
    }
    if (deepLinkTarget !== targetId) {
      deepLinkTarget = targetId
      deepLinkPages = 0
      lastDeepLinkRowCount = -1
      templateLinkNotice.value = ''
    }
    if (appliedTemplateLink === targetId) return
    const match = loadedRows.find((row) => row.id === targetId)
    if (match) {
      appliedTemplateLink = targetId
      templateLinkNotice.value = ''
      select(match)
      return
    }
    if (isLoading || isRefreshing || failure) return
    if (hasMore && loadedRows.length > 0 && deepLinkPages < maxDeepLinkPages) {
      if (loadedRows.length !== lastDeepLinkRowCount) {
        lastDeepLinkRowCount = loadedRows.length
        deepLinkPages++
        void load()
      }
      return
    }
    if (!hasMore || deepLinkPages >= maxDeepLinkPages) {
      appliedTemplateLink = targetId
      templateLinkNotice.value =
        'Die angeforderte Kursvorlage wurde nicht gefunden oder ist nicht freigegeben.'
    }
  },
  { immediate: true },
)
</script>

<template>
  <div class="flex items-start gap-6">
    <section class="grid min-w-0 flex-1 gap-5" aria-label="Kursvorlagen">
      <PageHeader
        accent="lilac"
        :level="2"
        title="Kursvorlagen"
        description="Vorlagen anlegen, strukturieren und für neue Durchführungen wiederverwenden."
      >
        <template #actions>
          <span
            class="rounded-full bg-default/80 px-3 py-1.5 text-xs font-semibold tabular-nums text-muted ring-1 ring-hairline/80"
            aria-live="polite"
          >
            {{ filteredListItems.length }} von {{ rows.length }} geladenen Vorlagen
          </span>
          <UButton
            v-if="canBulkSelect"
            type="button"
            :color="bulkMode ? 'primary' : 'neutral'"
            :variant="bulkMode ? 'solid' : 'outline'"
            size="sm"
            icon="i-lucide-square-check"
            :class="[
              'shrink-0 rounded-full',
              bulkMode
                ? 'btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110'
                : '',
            ]"
            :disabled="saving || reviewing"
            :aria-pressed="bulkMode"
            @click="bulkMode = !bulkMode"
          >
            Mehrfachauswahl
          </UButton>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-download"
            class="shrink-0 rounded-full"
            :disabled="!visible.length || !filteredVisible.length"
            @click="exportTemplatesCsv(false)"
          >
            CSV-Export
          </UButton>
        </template>
      </PageHeader>
      <TemplateDirectoryFilters
        v-model:search="search"
        v-model:status-filter="statusFilter"
        v-model:exam-filter="examFilter"
        v-model:owner-filter="ownerFilter"
        v-model:sort-by="sortBy"
        :can-manage="canManage"
        :saving="saving"
        :reviewing="reviewing"
        :refreshing="refreshing"
        :actor-id="actorId"
        :owner-options="ownerOptions"
        :has-platform-templates="hasPlatformTemplates"
        :active-filters="activeFilters"
        :filter-presets="filterPresets"
        @open-new="editor = 'new'"
        @remove-filter="clearFilter"
        @reset-filters="resetAllFilters"
        @save-preset="saveCurrentPreset"
        @apply-preset="applyPreset"
        @remove-preset="removePreset"
      />
      <UAlert
        v-if="templateLinkNotice"
        color="warning"
        variant="subtle"
        role="status"
        :description="templateLinkNotice"
      />
      <TemplateRemovalNotices
        :access-error="accessError"
        :success="success"
        :operation-error="operationError"
        :saving="saving"
        :uncertain="uncertain"
        :pending="pending"
        @retry-access="retry++"
        @retry-attempt="execute()"
        @resume="execute"
      />
      <TemplateDirectoryBulkSection
        :can-bulk-manage="canBulkManage"
        :can-plan="canPlan"
        :can-manage="canManage"
        :show-bulk-bar="showBulkBar"
        :bulk-mode="bulkMode"
        :items="filteredListItems"
        :selected-id="selected?.id"
        :selected-ids="selectedIds"
        :selected-active-count="selectedActiveTemplates.length"
        :selected-archived-count="selectedArchivedTemplates.length"
        :selected-removable-count="selectedRemovableTargets.length"
        :owners="owners"
        :loading="loading"
        :list-failure="listFailure"
        :more="more"
        :saving="saving"
        :duplicating="duplicating"
        :exporting="exporting"
        @select-all="selectAllVisible"
        @clear="clearSelection"
        @action="handleBulkMenu"
        @exit-bulk-mode="exitBulkMode"
        @toggle-select="toggleSelect"
        @select="select"
        @edit="openEdit"
        @review="preview"
        @duplicate="openDuplicate"
        @toggle-archive="openArchiveConfirm([$event], !$event.archived_at)"
        @load="load"
      />
      <TemplateDirectoryList
        v-if="!canBulkManage"
        :total="rows.length"
        :items="filteredListItems"
        :selected-id="selected?.id"
        :loading="loading"
        :list-failure="listFailure"
        :more="more"
        :saving="saving"
        :owners="owners"
        @select="select"
        @review="preview"
        @load="load"
      />
    </section>
    <TemplateDirectoryInspector
      v-model:editor="editor"
      v-model:acknowledged="acknowledged"
      v-model:confirmation="confirmation"
      :selected="selected"
      :owners="owners"
      :roles="roles"
      :can-plan="canPlan"
      :show-actions="canShowActions"
      :reviewing="reviewing"
      :removable="selected ? removable(selected) : false"
      :saving="saving"
      :duplicating="duplicating"
      :checking="checking"
      :plan="plan"
      :linked="linked"
      :review-error="reviewError"
      @deselect="select()"
      @confirm="confirm"
      @cancel-review="cancelReview"
      @preview="preview"
      @duplicate="openDuplicate"
      @saved="saved"
    />

    <TemplateDirectoryDuplicateModal
      :target="duplicateTarget"
      :duplicating="duplicating"
      @close="closeDuplicate"
      @submit="submitDuplicate"
    />

    <TemplateDirectoryBulkDeleteModal
      :open="bulkDialogOpen"
      :loading="bulkLoading"
      :saving="saving"
      :items="bulkItems"
      :notice="bulkNotice"
      @close="closeBulkDelete"
      @confirm="executeBulkDelete"
    />

    <TemplateDirectoryArchiveModal
      :target="archiveConfirm"
      :saving="saving"
      @close="closeArchiveConfirm"
      @confirm="confirmArchiveAction"
    />
  </div>
</template>
