<script setup lang="ts">
import { computed, provide } from 'vue'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { COURSE_READINESS_KEY, useCourseDirectoryPanel } from '~/composables/courses/useCourseDirectoryPanel'
import CourseDirectoryCard from '~/components/organisms/CourseDirectoryCard.vue'
import CourseDirectoryPanelBulkArchiveModal from '~/components/organisms/CourseDirectoryPanelBulkArchiveModal.vue'
import CourseDirectoryPanelBulkDeleteModal from '~/components/organisms/CourseDirectoryPanelBulkDeleteModal.vue'

const props = defineProps<{
  actor?: string
  selected: string
  canPlan: boolean
  showActions?: boolean
  refreshTick: number
  templateFilter?: string
}>()

const emit = defineEmits<{
  refresh: []
  select: [id: string]
  quickEdit: [id: string]
  quickDelete: [id: string]
  clearTemplate: []
}>()

const {
  search,
  entries,
  readinessByRun,
  status,
  offer,
  lecturer,
  company,
  phase,
  mine,
  sort,
  normalizedTemplateFilter,
  templateFilterLabel,
  filtered,
  facets,
  filterPresets,
  saveCurrentPreset,
  applyFilterPreset,
  removeFilterPreset,
  loading,
  more,
  lastLoadAppend,
  failure,
  load,
  rows,
  selectionMode,
  selectedIds,
  bulkBusy,
  bulkNotice,
  bulkArchiveDialog,
  bulkDeleteOpen,
  bulkDeleteLoading,
  bulkDeleteError,
  bulkDeleteItems,
  bulkDeleteAck,
  bulkDeleteConfirmText,
  selectedRows,
  selectedActiveRows,
  selectedArchivedRows,
  selectedPublishableRows,
  selectedUnpublishableRows,
  canBulkArchive,
  canBulkRestore,
  confirmableDeleteItems,
  canConfirmBulkDelete,
  toggleSelect,
  selectAllVisible,
  clearSelection,
  openBulkArchive,
  executeBulkArchive,
  openBulkDeletePreview,
  publishCourseRuns,
  duplicateCourseRuns,
  onQuickDuplicate,
  onQuickPublish,
  onQuickArchive,
  exportBulkJson,
  executeBulkDelete,
} = useCourseDirectoryPanel({
  props,
  onRefresh: () => emit('refresh'),
})

const { roles } = useSessionRoles(() => false)
const isAdmin = computed(() => roles.value.includes('admin') || roles.value.includes('owner'))

provide(COURSE_READINESS_KEY, readinessByRun)
</script>

<template>
  <CourseDirectoryCard
    v-model:search="search"
    v-model:status="status"
    v-model:offer="offer"
    v-model:lecturer="lecturer"
    v-model:company="company"
    v-model:phase="phase"
    v-model:mine="mine"
    v-model:sort="sort"
    :lecturers="facets.lecturers"
    :companies="facets.companies"
    :can-filter-mine="!!actor"
    :total="entries.length"
    :filtered="filtered"
    :selected="selected"
    :loading="loading"
    :more="more"
    :failure="failure"
    :can-plan="canPlan"
    :can-archive="isAdmin"
    :show-actions="showActions"
    :template-filter="normalizedTemplateFilter"
    :template-filter-label="templateFilterLabel"
    :selection-mode="selectionMode"
    :selected-ids="selectedIds"
    :bulk-busy="bulkBusy"
    :bulk-notice="bulkNotice"
    :can-bulk-archive="canBulkArchive"
    :can-bulk-restore="canBulkRestore"
    :selected-active-count="selectedActiveRows.length"
    :selected-archived-count="selectedArchivedRows.length"
    :selected-publishable-count="selectedPublishableRows.length"
    :selected-unpublishable-count="selectedUnpublishableRows.length"
    :presets="filterPresets"
    @refresh="emit('refresh')"
    @select="emit('select', $event)"
    @clear-template="emit('clearTemplate')"
    @toggle-selection-mode="selectionMode = !selectionMode"
    @toggle-select="toggleSelect"
    @select-all-visible="selectAllVisible"
    @clear-selection="clearSelection"
    @request-bulk-archive="openBulkArchive"
    @request-bulk-publish="
      (publish) => publishCourseRuns(publish ? selectedPublishableRows : selectedUnpublishableRows, publish)
    "
    @request-bulk-duplicate="duplicateCourseRuns(selectedRows)"
    @request-bulk-json-export="exportBulkJson(selectedRows)"
    @request-bulk-delete-preview="openBulkDeletePreview"
    @quick-duplicate="onQuickDuplicate"
    @quick-publish="onQuickPublish"
    @quick-archive="onQuickArchive"
    @quick-edit="emit('quickEdit', $event)"
    @quick-delete="emit('quickDelete', $event)"
    @save-preset="saveCurrentPreset"
    @apply-preset="applyFilterPreset"
    @delete-preset="removeFilterPreset"
    @retry="load(lastLoadAppend)"
    @load-more="load(true)"
  >
    <template #removal>
      <slot name="removal" />
    </template>
    <template #actions>
      <slot name="actions" :rows="rows" />
    </template>
    <template #export>
      <slot name="export" :rows="rows" />
    </template>
  </CourseDirectoryCard>

  <CourseDirectoryPanelBulkArchiveModal
    :mode="bulkArchiveDialog"
    :rows="bulkArchiveDialog === 'archive' ? selectedActiveRows : selectedArchivedRows"
    :busy="bulkBusy"
    @close="clearSelection()"
    @confirm="executeBulkArchive"
  />

  <CourseDirectoryPanelBulkDeleteModal
    :open="bulkDeleteOpen"
    :loading="bulkDeleteLoading"
    :error="bulkDeleteError"
    :items="bulkDeleteItems"
    :selected-count="selectedRows.length"
    :confirmable-count="confirmableDeleteItems.length"
    :can-confirm="canConfirmBulkDelete"
    :busy="bulkBusy"
    :ack="bulkDeleteAck"
    :confirm-text="bulkDeleteConfirmText"
    @close="bulkDeleteOpen = false"
    @confirm="executeBulkDelete"
    @update:ack="bulkDeleteAck = $event"
    @update:confirm-text="bulkDeleteConfirmText = $event"
  />
</template>
