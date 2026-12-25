<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { defineAsyncComponent } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FileFiltersBar from '~/components/organisms/FileFiltersBar.vue'
import FileList from '~/components/organisms/FileList.vue'
import { useFileLibraryPanel, type FileLabelPatch } from '~/composables/files/useFileLibraryPanel'
import type { LibraryFile } from '~/lib/files'
import type { RequestContext } from '~/lib/scoped-rpc'

const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)
const FileLibraryDropModal = defineAsyncComponent(
  () => import('~/components/organisms/FileLibraryDropModal.vue'),
)
const FileLibraryArchiveModal = defineAsyncComponent(
  () => import('~/components/organisms/FileLibraryArchiveModal.vue'),
)
const FileLibraryLabelModal = defineAsyncComponent(
  () => import('~/components/organisms/FileLibraryLabelModal.vue'),
)

const props = defineProps<{
  ctx: RequestContext
  selectedId?: string
  revision: number
  initialSearch: string
  searchRevision?: number
  teaching?: boolean
}>()

const issue = defineModel<string>('issue', { required: true })
const message = defineModel<string>('message', { required: true })
const loading = defineModel<boolean>('loading', { required: true })

const emit = defineEmits<{
  inspect: [item: LibraryFile]
  removed: [ids: string[], archived: boolean]
  updated: [patches: FileLabelPatch[]]
}>()

const {
  filters,
  scopeFilter,
  statusFilter,
  sort,
  rows,
  more,
  error,
  selection,
  selecting,
  count,
  batchKind,
  batchTotal,
  batch,
  canDeleteDocs,
  archiveDialogOpen,
  archiveTargets,
  labelDialogOpen,
  applyFolder,
  applyTags,
  tagMode,
  bulkFolder,
  bulkTags,
  deleteQueue,
  deleteTotal,
  deleteDone,
  deleteSkipped,
  dropDragging,
  dropQueue,
  dropDialogOpen,
  dropKind,
  dropFolder,
  folderSuggestions,
  tagSuggestions,
  sortedRows,
  selectedSizeLabel,
  zipEligibleRows,
  softDeletableIds,
  archivableRows,
  labelableRows,
  activeDeleteTarget,
  archiveSkippedCount,
  dropKindItems,
  resetFilters,
  startSelect,
  toggle,
  toggleAll,
  selectAll,
  resetSelection,
  clearSelection,
  downloadRow,
  exportCsv,
  exportJson,
  zip,
  openBulkArchive,
  openSingleArchive,
  closeArchiveDialog,
  confirmArchive,
  openLabelDialog,
  onBulkFolderInput,
  onBulkTagsInput,
  confirmBulkLabels,
  onLibraryDragOver,
  onLibraryDragLeave,
  onLibraryDrop,
  closeDropDialog,
  confirmDropUpload,
  startBulkDelete,
  startSinglePermanentDelete,
  onItemDeleted,
  onItemSkipped,
  onDeleteDialogOpen,
  load,
  setDropKind,
} = useFileLibraryPanel(props, {
  config: useRuntimeConfig().public,
  issue,
  message,
  loading,
  onRemoved: (ids, archived) => emit('removed', ids, archived),
  onUpdated: (patches) => emit('updated', patches),
})
</script>

<template>
  <div
    class="relative grid min-w-0 gap-4 rounded-2xl transition-colors"
    :class="dropDragging ? 'ring-2 ring-primary ring-offset-2' : ''"
    @dragover="onLibraryDragOver"
    @dragleave="onLibraryDragLeave"
    @drop="onLibraryDrop"
  >
    <div
      v-if="dropDragging"
      role="status"
      class="pointer-events-none absolute inset-0 z-20 grid place-items-center rounded-2xl border-2 border-dashed border-primary bg-default/80 p-6 backdrop-blur-md"
    >
      <div class="grid justify-items-center gap-2 text-center">
        <span class="grid size-12 place-items-center rounded-2xl bg-primary/15 text-primary">
          <UIcon name="i-lucide-upload" class="size-6" aria-hidden="true" />
        </span>
        <p class="text-base font-semibold">Dateien hier ablegen</p>
        <p class="text-sm text-muted">Kategorie und optionalen Ordner im nächsten Schritt wählen.</p>
      </div>
    </div>
    <FileFiltersBar
      v-model:search="filters.search"
      v-model:kind="filters.kind"
      v-model:scope-filter="scopeFilter"
      v-model:status-filter="statusFilter"
      v-model:folder="filters.folder"
      v-model:tag="filters.tag"
      v-model:mine="filters.mine"
      v-model:sort="sort"
      :has-rows="!!rows.length"
      :selecting="selecting"
      :selected-count="selection.size"
      :selected-size-label="selectedSizeLabel"
      :zip-eligible-count="zipEligibleRows.length"
      :can-archive-selected="!!archivableRows.length"
      :can-label-selected="!!labelableRows.length"
      :can-delete-docs="canDeleteDocs"
      :batch-active="!!batch"
      :batch-kind="batchKind"
      :batch-count="count"
      :batch-total="batchTotal"
      :folder-suggestions="folderSuggestions"
      :tag-suggestions="tagSuggestions"
      @start-select="startSelect"
      @select-all="selectAll"
      @clear-selection="resetSelection"
      @zip="zip"
      @label-selected="openLabelDialog"
      @archive-selected="openBulkArchive"
      @delete-selected="startBulkDelete"
      @export-csv="exportCsv"
      @export-json="exportJson"
      @cancel-select="clearSelection"
      @reset-filters="resetFilters"
    />
    <p v-if="issue" role="alert" class="text-danger">{{ issue }}</p>
    <p v-if="message" role="status">{{ message }}</p>
    <FileList
      v-if="sortedRows.length"
      :rows="sortedRows"
      :selecting="selecting"
      :selection="selection"
      :selected-id="selectedId"
      :batch-active="!!batch"
      selectable
      :can-delete-docs="canDeleteDocs"
      :soft-deletable-ids="softDeletableIds"
      @toggle="toggle"
      @toggle-all="toggleAll"
      @inspect="$emit('inspect', $event)"
      @download="downloadRow"
      @soft-delete="openSingleArchive"
      @permanent-delete="startSinglePermanentDelete"
    />
    <AsyncState v-if="loading" state="loading" variant="rows" />
    <AsyncState v-else-if="error" :state="error" @retry="load(Boolean(more))" />
    <div v-else-if="!sortedRows.length && more" class="grid justify-items-center gap-2">
      <AsyncState state="empty" message="Auf den bisher geladenen Seiten keine passenden Dateien gefunden." />
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        @click="load(true)"
      >
        Weitere Dateien durchsuchen
      </UButton>
    </div>
    <AsyncState v-else-if="!sortedRows.length" state="empty" message="Keine passenden Dateien gefunden." />
    <InfiniteSentinel v-else-if="more" @visible="load(true)" />
  </div>
  <FileLibraryDropModal
    v-if="dropDialogOpen && dropQueue.length > 0"
    v-model:drop-folder="dropFolder"
    :drop-queue="dropQueue"
    :drop-kind="dropKind"
    :drop-kind-items="dropKindItems"
    :batch-active="!!batch"
    @update:drop-kind="setDropKind"
    @close="closeDropDialog"
    @confirm="confirmDropUpload"
  />
  <FileLibraryArchiveModal
    v-if="archiveDialogOpen && archiveTargets.length > 0"
    :targets="archiveTargets"
    :skipped-count="archiveSkippedCount"
    :batch-active="!!batch"
    @close="closeArchiveDialog"
    @confirm="confirmArchive"
  />
  <FileLibraryLabelModal
    v-if="labelDialogOpen"
    v-model:open="labelDialogOpen"
    v-model:apply-folder="applyFolder"
    v-model:apply-tags="applyTags"
    v-model:tag-mode="tagMode"
    :labelable-count="labelableRows.length"
    :bulk-folder="bulkFolder"
    :bulk-tags="bulkTags"
    :batch-active="!!batch"
    @folder-input="onBulkFolderInput"
    @tags-input="onBulkTagsInput"
    @confirm="confirmBulkLabels"
  />
  <PermanentDeletionDialog
    v-if="canDeleteDocs && activeDeleteTarget"
    :key="activeDeleteTarget.id"
    :open="true"
    :ctx="ctx"
    kind="document"
    :target-id="activeDeleteTarget.id"
    :target-label="
      deleteTotal > 1
        ? `${deleteDone + deleteSkipped + 1} / ${deleteTotal}: ${activeDeleteTarget.original_name}`
        : activeDeleteTarget.original_name
    "
    :can-skip="deleteQueue.length > 1"
    @update:open="onDeleteDialogOpen"
    @deleted="onItemDeleted"
    @skip="onItemSkipped"
  />
</template>
