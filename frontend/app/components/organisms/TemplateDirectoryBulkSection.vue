<script setup lang="ts">
import { computed } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import BulkSelectionBar, { type MenuActionItem } from '~/components/molecules/BulkSelectionBar.vue'
import TemplateRow from '~/components/molecules/TemplateRow.vue'
import type { CourseTemplate } from '~/lib/template-library'

const props = defineProps<{
  canBulkManage: boolean
  canPlan: boolean
  canManage: boolean
  showBulkBar: boolean
  bulkMode: boolean
  items: readonly { row: CourseTemplate; removable: boolean }[]
  selectedId?: string
  selectedIds: ReadonlySet<string>
  selectedActiveCount: number
  selectedArchivedCount: number
  selectedRemovableCount: number
  owners: ReadonlyMap<string, string>
  loading: boolean
  listFailure?: 'denied' | 'unavailable'
  more: boolean
  saving: boolean
  duplicating: boolean
  exporting: boolean
}>()

const emit = defineEmits<{
  selectAll: []
  clear: []
  action: [key: string]
  exitBulkMode: []
  toggleSelect: [id: string, shiftKey: boolean]
  select: [row: CourseTemplate]
  edit: [row: CourseTemplate]
  review: [row: CourseTemplate]
  duplicate: [row: CourseTemplate]
  toggleArchive: [row: CourseTemplate]
  load: []
}>()

const bulkMenuItems = computed<MenuActionItem[]>(() => [
  ...(props.selectedIds.size > 0
    ? [
        {
          key: 'duplicate',
          label: `Duplizieren (${props.selectedIds.size})`,
          icon: 'i-lucide-copy',
          disabled: Boolean(props.saving || props.duplicating),
        } satisfies MenuActionItem,
        {
          key: 'json',
          label: `Auswahl JSON (${props.selectedIds.size})`,
          icon: 'i-lucide-file-json',
          disabled: Boolean(props.saving || props.exporting),
        } satisfies MenuActionItem,
        {
          key: 'csv',
          label: `Auswahl CSV (${props.selectedIds.size})`,
          icon: 'i-lucide-download',
          disabled: Boolean(props.saving),
        } satisfies MenuActionItem,
      ]
    : []),
  ...(props.selectedActiveCount > 0
    ? [
        {
          key: 'archive',
          label: `Archivieren (${props.selectedActiveCount})`,
          icon: 'i-lucide-archive',
          disabled: Boolean(props.saving),
          separatorBefore: true,
        } satisfies MenuActionItem,
      ]
    : []),
  ...(props.selectedArchivedCount > 0
    ? [
        {
          key: 'restore',
          label: `Wiederherstellen (${props.selectedArchivedCount})`,
          icon: 'i-lucide-archive',
          disabled: Boolean(props.saving),
        } satisfies MenuActionItem,
      ]
    : []),
  ...(props.selectedRemovableCount > 0
    ? [
        {
          key: 'delete',
          label: `Endgültig löschen (${props.selectedRemovableCount})`,
          icon: 'i-lucide-trash-2',
          destructive: true,
          disabled: Boolean(props.saving),
          separatorBefore: true,
        } satisfies MenuActionItem,
      ]
    : []),
])

function canEditTemplate(row: CourseTemplate) {
  if (props.canPlan) return true
  if (!props.canManage) return false
  return Boolean(
    row.owner_organisation_id && (props.owners.size === 0 || props.owners.has(row.owner_organisation_id)),
  )
}

function onToggleSelect(id: string, shiftKey: boolean) {
  emit('toggleSelect', id, shiftKey)
}
</script>

<template>
  <BulkSelectionBar
    :count="selectedIds.size"
    :total="items.length"
    :label="selectedIds.size === 1 ? '1 Vorlage ausgewählt' : `${selectedIds.size} Vorlagen ausgewählt`"
    :busy="saving"
    :always-show="showBulkBar"
    :items="bulkMenuItems"
    actions-label="Aktionen"
    @select-all="emit('selectAll')"
    @clear="emit('clear')"
    @action="emit('action', $event)"
  >
    <template #actions>
      <UButton
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        square
        icon="i-lucide-x"
        class="rounded-full"
        aria-label="Mehrfachauswahl beenden"
        :disabled="saving"
        @click="emit('exitBulkMode')"
      />
    </template>
  </BulkSelectionBar>
  <section v-if="canBulkManage" class="min-w-0 space-y-4" aria-label="Geladene Kursvorlagen">
    <ul v-if="items.length" class="grid grid-cols-[repeat(auto-fill,minmax(min(100%,17rem),1fr))] gap-4">
      <TemplateRow
        v-for="item in items"
        :key="item.row.id"
        :item="item.row"
        :selected="selectedId === item.row.id"
        :removable="item.removable"
        :editable="canEditTemplate(item.row)"
        :selectable="true"
        :checked="selectedIds.has(item.row.id)"
        :busy="saving"
        :owner-name="item.row.owner_organisation_id ? owners.get(item.row.owner_organisation_id) : undefined"
        @toggle-select="onToggleSelect"
        @select="bulkMode ? emit('toggleSelect', item.row.id, false) : emit('select', item.row)"
        @edit="emit('edit', item.row)"
        @review="emit('review', item.row)"
        @duplicate="emit('duplicate', item.row)"
        @toggle-archive="emit('toggleArchive', item.row)"
      />
    </ul>
    <AsyncState v-if="loading" state="loading" :variant="items.length ? 'inline' : 'cards'" />
    <AsyncState v-else-if="listFailure" :state="listFailure" @retry="emit('load')" />
    <AsyncState v-else-if="!items.length" state="empty" message="Keine passenden Vorlagen geladen." />
    <InfiniteSentinel v-if="more && !loading && !listFailure" @visible="emit('load')" />
  </section>
</template>
