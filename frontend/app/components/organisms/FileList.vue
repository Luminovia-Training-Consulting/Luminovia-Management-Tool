<script setup lang="ts">
import { computed, ref } from 'vue'
import { fileSize, kinds, scopes, statuses, type LibraryFile } from '~/lib/files'
import { portalCardClass } from '~/lib/tones'

const props = withDefaults(
  defineProps<{
    rows: LibraryFile[]
    selecting: boolean
    selection: ReadonlySet<string>
    selectedId?: string
    batchActive: boolean
    selectable?: boolean
    canDeleteDocs?: boolean
    softDeletableIds?: ReadonlySet<string>
  }>(),
  {
    selectable: false,
    canDeleteDocs: false,
    softDeletableIds: undefined,
  },
)

const emit = defineEmits<{
  toggle: [item: LibraryFile, shiftKey?: boolean]
  'toggle-all': [checked: boolean]
  inspect: [item: LibraryFile]
  download: [item: LibraryFile]
  'soft-delete': [item: LibraryFile]
  'permanent-delete': [item: LibraryFile]
}>()

const pendingShift = ref(false)
const openMenuId = ref<string>()

const allSelected = computed(
  () => props.rows.length > 0 && props.rows.every((row) => props.selection.has(row.id)),
)
const selectedCount = computed(() => props.rows.filter((row) => props.selection.has(row.id)).length)

function mimeIcon(row: LibraryFile): string {
  const mime = row.mime_type.toLowerCase()
  const name = row.original_name.toLowerCase()
  if (mime.startsWith('image/')) return 'i-lucide-file-image'
  if (mime.startsWith('audio/')) return 'i-lucide-file-audio'
  if (mime.startsWith('video/')) return 'i-lucide-file-video'
  if (
    mime.includes('spreadsheet') ||
    mime.includes('excel') ||
    mime === 'text/csv' ||
    /\.(xlsx?|csv|ods)$/.test(name)
  ) {
    return 'i-lucide-file-spreadsheet'
  }
  if (
    mime.includes('zip') ||
    mime.includes('tar') ||
    mime.includes('gzip') ||
    /\.(zip|7z|rar|tar|gz)$/.test(name)
  ) {
    return 'i-lucide-file-archive'
  }
  if (
    mime.includes('json') ||
    mime.includes('xml') ||
    mime.includes('javascript') ||
    /\.(json|xml|html|css|ts|js|md)$/.test(name)
  ) {
    return 'i-lucide-file-code'
  }
  if (
    mime.includes('pdf') ||
    mime.startsWith('text/') ||
    mime.includes('word') ||
    /\.(pdf|docx?|odt|txt|rtf)$/.test(name)
  ) {
    return 'i-lucide-file-text'
  }
  return 'i-lucide-file'
}

function canDownloadRow(row: LibraryFile) {
  return row.status === 'clean' && Boolean(row.current_version_id)
}
function canSoftDelete(row: LibraryFile) {
  return Boolean(props.softDeletableIds?.has(row.id))
}
function hasRowDeleteActions(row: LibraryFile) {
  return props.selectable && (canSoftDelete(row) || props.canDeleteDocs)
}
function captureShift(event: MouseEvent) {
  pendingShift.value = event.shiftKey
}
function onCheckboxToggle(row: LibraryFile) {
  const shift = pendingShift.value
  pendingShift.value = false
  emit('toggle', row, shift)
}
function onRowClick(event: MouseEvent, row: LibraryFile) {
  if (props.selecting) emit('toggle', row, event.shiftKey)
  else emit('inspect', row)
}
function requestSoftDelete(row: LibraryFile) {
  openMenuId.value = undefined
  emit('soft-delete', row)
}
function requestPermanentDelete(row: LibraryFile) {
  openMenuId.value = undefined
  emit('permanent-delete', row)
}
</script>

<template>
  <UCard :class="portalCardClass({ accent: 'pink' })" class="overflow-hidden" :ui="{ body: 'p-0 sm:p-0' }">
    <div
      v-if="selectable && rows.length"
      class="flex flex-wrap items-center justify-between gap-2 border-b border-hairline/80 bg-surface-muted/40 px-4 py-2 text-xs text-muted-foreground"
    >
      <UCheckbox
        :model-value="allSelected"
        :disabled="batchActive"
        class="min-h-8 text-xs font-medium text-foreground"
        aria-label="Alle geladenen Dateien auswählen"
        :label="selectedCount ? `${selectedCount} / ${rows.length} ausgewählt` : 'Alle auswählen'"
        @update:model-value="emit('toggle-all', $event === true)"
      />
      <span v-if="rows.length > 1" class="hidden sm:inline">Umschalt + Klick für Bereichsauswahl</span>
    </div>
    <ul class="divide-y divide-hairline/80">
      <li
        v-for="row in rows"
        :key="row.id"
        class="list-row-virtual flex min-w-0 items-center"
        :class="selection.has(row.id) ? 'bg-accent/35' : ''"
      >
        <div v-if="selectable" class="flex shrink-0 items-center ps-3" @click.capture="captureShift">
          <UCheckbox
            :model-value="selection.has(row.id)"
            :disabled="batchActive"
            :aria-label="`${row.original_name} auswählen`"
            class="min-h-11"
            @update:model-value="onCheckboxToggle(row)"
          />
        </div>
        <UButton
          color="neutral"
          variant="ghost"
          class="h-auto min-w-0 flex-1 justify-start gap-3 rounded-none p-4 text-left whitespace-normal"
          :class="selectable ? 'ps-2' : ''"
          :aria-pressed="selecting ? selection.has(row.id) : selectedId === row.id"
          :disabled="selecting && batchActive"
          @click="onRowClick($event, row)"
        >
          <UBadge v-if="selecting && selection.has(row.id)" color="primary" variant="subtle">
            Ausgewählt
          </UBadge>
          <UIcon v-else :name="mimeIcon(row)" class="size-4 shrink-0 text-tone" aria-hidden="true" />
          <span class="grid min-w-0 flex-1 gap-1">
            <strong class="wrap-anywhere">{{ row.original_name }}</strong>
            <span class="text-xs font-normal text-muted-foreground">
              {{ kinds[row.kind as keyof typeof kinds] ?? row.kind }} · {{ scopes[row.scope] }} ·
              {{ fileSize(row.size_bytes) }}
            </span>
            <span
              v-if="row.personal_folder || row.personal_tags?.length"
              class="text-xs font-normal wrap-anywhere"
            >
              {{ [row.personal_folder, ...(row.personal_tags ?? [])].filter(Boolean).join(' · ') }}
            </span>
          </span>
          <UBadge v-if="row.status !== 'clean'" color="neutral" variant="soft">
            {{ statuses[row.status] ?? row.status }}
          </UBadge>
          <UIcon
            name="i-lucide-chevron-right"
            class="size-4 shrink-0 text-muted-foreground"
            aria-hidden="true"
          />
        </UButton>
        <div v-if="!selecting" class="flex shrink-0 items-center gap-0.5 pe-2">
          <UButton
            v-if="canDownloadRow(row)"
            color="neutral"
            variant="ghost"
            size="sm"
            square
            icon="i-lucide-download"
            class="rounded-full text-muted-foreground hover:text-foreground"
            :aria-label="`${row.original_name} herunterladen`"
            title="Herunterladen"
            :disabled="batchActive"
            @click="emit('download', row)"
          />
          <UPopover
            v-if="hasRowDeleteActions(row)"
            :open="openMenuId === row.id"
            :content="{ align: 'end', side: 'bottom', sideOffset: 6 }"
            :ui="{ content: 'grid w-52 gap-1 p-2' }"
            @update:open="(value: boolean) => (openMenuId = value ? row.id : undefined)"
          >
            <UButton
              color="neutral"
              variant="ghost"
              size="sm"
              square
              icon="i-lucide-trash-2"
              class="rounded-full text-muted-foreground hover:text-destructive"
              aria-label="Dateioptionen"
              title="Dateioptionen"
              :disabled="batchActive"
            />
            <template #content>
              <UButton
                v-if="canSoftDelete(row)"
                color="neutral"
                variant="ghost"
                size="sm"
                icon="i-lucide-trash-2"
                class="w-full justify-start"
                :disabled="batchActive"
                @click="requestSoftDelete(row)"
              >
                Archivieren
              </UButton>
              <UButton
                v-if="canDeleteDocs"
                color="error"
                variant="ghost"
                size="sm"
                icon="i-lucide-trash-2"
                class="w-full justify-start"
                :disabled="batchActive"
                @click="requestPermanentDelete(row)"
              >
                Endgültig löschen
              </UButton>
            </template>
          </UPopover>
        </div>
      </li>
    </ul>
  </UCard>
</template>
