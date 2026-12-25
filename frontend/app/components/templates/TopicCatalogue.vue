<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import TopicCatalogueBulkBar from '~/components/organisms/TopicCatalogueBulkBar.vue'
import TopicCatalogueCard from '~/components/organisms/TopicCatalogueCard.vue'
import TopicCatalogueFilters from '~/components/organisms/TopicCatalogueFilters.vue'
import { useTopicCatalogue } from '~/composables/topics/useTopicCatalogue'
import type { AdminContext } from '~/lib/admin'

const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)
const TopicLecturerAssign = defineAsyncComponent(
  () => import('~/components/templates/TopicLecturerAssign.vue'),
)
const TopicTransfer = defineAsyncComponent(() => import('./TopicTransfer.vue'))
const TopicCatalogueBulkConfirmModal = defineAsyncComponent(
  () => import('~/components/organisms/TopicCatalogueBulkConfirmModal.vue'),
)
const TopicCatalogueEditModal = defineAsyncComponent(
  () => import('~/components/organisms/TopicCatalogueEditModal.vue'),
)

const props = defineProps<{ ctx: AdminContext }>()

const {
  assigningTopics,
  canAssign,
  canDelete,
  deleteQueue,
  deleteTotal,
  deleteDone,
  filterOpen,
  copiedId,
  activeDeleteTarget,
  manage,
  search,
  kind,
  hierarchy,
  usage,
  sortBy,
  archived,
  retry,
  limit,
  popoverFilterCount,
  items,
  state,
  refreshing,
  selected,
  draft,
  open,
  archive,
  busy,
  notice,
  warning,
  selectedIds,
  confirmBulk,
  kindFilterItems,
  kindItems,
  hierarchyFilterItems,
  usageFilterItems,
  sortFilterItems,
  parentItems,
  parentLabel,
  displayedItems,
  selectedActiveItems,
  selectedArchivedItems,
  activeFilters,
  resetAllFilters,
  startBulkDelete,
  startSingleDelete,
  skipDeleteQueue,
  onTopicDeleted,
  onDeleteDialogOpen,
  setNextShiftKey,
  toggleSelect,
  selectAllVisible,
  clearSelection,
  exportTopicsCsv,
  exportSelectedJson,
  runBulkArchive,
  show,
  duplicateTopic,
  copyTopicId,
  submit,
} = useTopicCatalogue(props)
</script>

<template>
  <div class="grid min-w-0 gap-4">
    <PageHeader :level="2" accent="peach" title="Themen, Werkzeuge und Sprachen">
      <template #actions>
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="busy || state !== 'ready' || !displayedItems.length"
          @click="exportTopicsCsv(false)"
        >
          CSV exportieren
        </UButton>
        <UButton
          v-if="manage"
          type="button"
          color="primary"
          variant="solid"
          class="rounded-full btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
          :disabled="busy"
          @click="show()"
          >Eintrag hinzufügen</UButton
        >
      </template>
    </PageHeader>
    <TopicCatalogueFilters
      v-model:search="search"
      v-model:kind="kind"
      v-model:hierarchy="hierarchy"
      v-model:usage="usage"
      v-model:sort-by="sortBy"
      v-model:archived="archived"
      v-model:filter-open="filterOpen"
      :manage="manage"
      :popover-filter-count="popoverFilterCount"
      :refreshing="refreshing"
      :active-filters="activeFilters"
      :kind-filter-items="kindFilterItems"
      :hierarchy-filter-items="hierarchyFilterItems"
      :usage-filter-items="usageFilterItems"
      :sort-filter-items="sortFilterItems"
      @reset-all="resetAllFilters"
    />
    <TopicTransfer v-if="manage" :ctx="ctx" :items="displayedItems" @changed="retry++" />
    <TopicCatalogueBulkBar
      v-if="manage && state === 'ready' && displayedItems.length"
      :selected-count="selectedIds.length"
      :displayed-count="displayedItems.length"
      :selected-active-count="selectedActiveItems.length"
      :selected-archived-count="selectedArchivedItems.length"
      :archived="archived"
      :can-assign="canAssign"
      :can-delete="canDelete"
      :busy="busy"
      @select-all="selectAllVisible"
      @clear="clearSelection"
      @export-csv="exportTopicsCsv(true)"
      @export-json="exportSelectedJson"
      @assign="assigningTopics = selectedActiveItems"
      @archive="confirmBulk = 'archive'"
      @restore="confirmBulk = 'restore'"
      @delete="startBulkDelete"
    />
    <UAlert
      v-if="deleteQueue.length && deleteTotal > 1"
      color="info"
      variant="subtle"
      role="status"
      :title="`Löschfortschritt: ${deleteDone} / ${deleteTotal} abgeschlossen.`"
    />
    <UAlert v-if="warning && !open" color="error" variant="subtle" role="alert" :title="warning" />
    <UAlert v-if="notice" color="info" variant="subtle" role="status" :title="notice" />
    <AsyncState v-if="state !== 'ready'" :state="state" @retry="retry++" />
    <AsyncState v-else-if="!displayedItems.length" state="empty" message="Keine passenden Einträge." />
    <template v-else>
      <p role="status" class="text-sm text-muted tabular-nums">
        {{ displayedItems.length }} Treffer
        {{ items.length === 500 ? '· Suche eingrenzen, maximal 500 Treffer' : '' }}
      </p>
      <TopicCatalogueCard
        v-for="item in displayedItems.slice(0, limit)"
        :key="item.id"
        :item="item"
        :parent-label-text="parentLabel(item.parent_id)"
        :manage="manage"
        :can-assign="canAssign"
        :can-delete="canDelete"
        :busy="busy"
        :selected="selectedIds.includes(item.id)"
        :copied="copiedId === item.id"
        @shift-pointerdown="setNextShiftKey"
        @toggle-select="toggleSelect(item.id, $event)"
        @edit="show(item)"
        @duplicate="duplicateTopic(item)"
        @toggle-archive="show(item, true)"
        @assign="assigningTopics = [item]"
        @delete="startSingleDelete(item)"
        @copy-id="copyTopicId(item.id)"
      />
      <InfiniteSentinel v-if="displayedItems.length > limit" :key="limit" @visible="limit += 30" />
    </template>
    <TopicCatalogueBulkConfirmModal
      v-if="confirmBulk"
      :mode="confirmBulk"
      :active-count="selectedActiveItems.length"
      :archived-count="selectedArchivedItems.length"
      :busy="busy"
      @close="confirmBulk = null"
      @confirm="runBulkArchive"
    />
    <TopicLecturerAssign
      v-if="assigningTopics.length"
      :open="assigningTopics.length > 0"
      :ctx="ctx"
      :topics="assigningTopics"
      @update:open="(value: boolean) => !value && (assigningTopics = [])"
    />
    <PermanentDeletionDialog
      v-if="activeDeleteTarget"
      :key="activeDeleteTarget.id"
      :open="!!activeDeleteTarget"
      :ctx="ctx"
      kind="topic"
      :target-id="activeDeleteTarget.id"
      :target-label="
        deleteQueue.length > 1
          ? `${deleteDone + 1} / ${deleteTotal}: ${activeDeleteTarget.label_de}`
          : activeDeleteTarget.label_de
      "
      :can-skip="deleteQueue.length > 0"
      @update:open="onDeleteDialogOpen"
      @skip="skipDeleteQueue"
      @deleted="onTopicDeleted"
    />
    <TopicCatalogueEditModal
      v-if="manage && open"
      v-model:open="open"
      v-model:draft="draft"
      :archive="archive"
      :selected="selected"
      :kind-items="kindItems"
      :parent-items="parentItems"
      :warning="warning"
      :busy="busy"
      @submit="submit"
    />
  </div>
</template>
