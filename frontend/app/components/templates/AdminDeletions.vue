<script setup lang="ts">
import { useToast } from '#imports'
import { defineAsyncComponent } from 'vue'
import { useAdminDeletions } from '~/composables/admin/useAdminDeletions'
import type { AdminContext } from '~/lib/admin'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AdminDeletionsLogCard from '~/components/organisms/AdminDeletionsLogCard.vue'
import AdminDeletionsSearchCard from '~/components/organisms/AdminDeletionsSearchCard.vue'

const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

const { ctx } = defineProps<{ ctx: AdminContext }>()
const toast = useToast()

const {
  state,
  error,
  searchError,
  refreshBusy,
  searchBusy,
  autoLoadPaused,
  resumingId,
  resumeFeedback,
  limit,
  kind,
  query,
  logSearch,
  logStatus,
  logKind,
  copiedKey,
  shiftPressed,
  removing,
  queue,
  queueIndex,
  searchPages,
  logStatusItems,
  filteredLog,
  logKindItems,
  searchKindItems,
  log,
  hasSearched,
  searchItems,
  deletableItems,
  selectedIds,
  selectedSet,
  selectedTargets,
  nextCursor,
  onLogStatusChange,
  copyValue,
  clearSelection,
  toggleSelection,
  selectAllDeletable,
  exportLogCsv,
  exportLogJson,
  exportSearchCsv,
  exportSearchJson,
  refresh,
  startQueue,
  removeSingle,
  stopQueue,
  skipQueueItem,
  done,
  onDialogOpen,
  search,
  previousSearchPage,
  resetSearchToFirst,
  resumeAutoLoad,
  resumeOperation,
} = useAdminDeletions({
  getCtx: () => ctx,
  notify: (payload) => toast.add(payload),
})
</script>
<template>
  <section class="grid min-w-0 gap-4">
    <PageHeader
      :level="2"
      accent="pink"
      compact
      title="Löschvorgänge"
      description="Status der Löschvorgänge einsehen. Endgültige Löschungen starten erst nach Auswahl eines Datensatzes und werden vor der Ausführung geprüft."
    />
    <UAlert
      v-if="resumeFeedback"
      :color="resumeFeedback.tone === 'destructive' ? 'error' : resumeFeedback.tone"
      variant="subtle"
      :role="resumeFeedback.tone === 'destructive' ? 'alert' : 'status'"
      :description="resumeFeedback.text"
    />
    <AsyncState v-if="!state" :state="error ?? 'loading'" variant="rows" @retry="refresh" />
    <template v-else>
      <UAlert v-if="error" color="error" variant="subtle" role="alert">
        <template #description>
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span>
              Status konnte nicht aktualisiert werden. Vorheriger Stand und Warteschlange bleiben erhalten.
            </span>
            <UButton
              type="button"
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="refreshBusy"
              @click="refresh"
            >
              Erneut versuchen
            </UButton>
          </div>
        </template>
      </UAlert>
      <AdminDeletionsLogCard
        v-model:log-search="logSearch"
        v-model:log-kind="logKind"
        v-model:limit="limit"
        :total-count="state.items.length"
        :filtered-count="filteredLog.length"
        :log="log"
        :log-kind-items="logKindItems"
        :log-status="logStatus"
        :log-status-items="logStatusItems"
        :resuming-id="resumingId"
        :refresh-busy="refreshBusy"
        :copied-key="copiedKey"
        @export-csv="exportLogCsv"
        @export-json="exportLogJson"
        @refresh="refresh"
        @status-change="onLogStatusChange"
        @resume="resumeOperation"
        @copy="copyValue"
      />
      <AdminDeletionsSearchCard
        v-if="state.kinds.length"
        v-model:kind="kind"
        v-model:query="query"
        v-model:shift-pressed="shiftPressed"
        :search-kind-items="searchKindItems"
        :search-busy="searchBusy"
        :has-searched="hasSearched"
        :search-items="searchItems"
        :search-page-count="searchPages.length"
        :deletable-count="deletableItems.length"
        :selected-ids="selectedIds"
        :selected-set="selectedSet"
        :selected-targets-count="selectedTargets.length"
        :queue-length="queue.length"
        :queue-index="queueIndex"
        :search-error="searchError"
        :auto-load-paused="autoLoadPaused"
        :next-cursor="nextCursor"
        :copied-key="copiedKey"
        @search="search"
        @export-csv="exportSearchCsv"
        @export-json="exportSearchJson"
        @previous-page="previousSearchPage"
        @reset-first="resetSearchToFirst"
        @select-all="selectAllDeletable"
        @clear-selection="clearSelection"
        @start-queue="startQueue"
        @skip-queue-item="skipQueueItem"
        @stop-queue="stopQueue"
        @toggle-selection="toggleSelection"
        @copy="copyValue"
        @remove-single="removeSingle"
        @resume-auto-load="resumeAutoLoad"
      />
    </template>
    <PermanentDeletionDialog
      v-if="removing"
      :key="removing.id"
      :open="!!removing"
      :ctx="ctx"
      :kind="removing.kind"
      :target-id="removing.id"
      :target-label="
        queue.length > 1 ? `${queueIndex + 1} / ${queue.length}: ${removing.label}` : removing.label
      "
      :can-skip="queue.length > 1"
      @update:open="onDialogOpen"
      @skip="skipQueueItem"
      @deleted="done"
    />
  </section>
</template>
