<script setup lang="ts">
import {
  ChevronRight,
  Download,
  File,
  FileArchive,
  FileAudio,
  FileCode,
  FileImage,
  FileSpreadsheet,
  FileText,
  FileVideo,
  Trash2,
} from 'lucide-vue-next'
import { computed, ref, type Component } from 'vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Popover from '~/components/ui/Popover.vue'
import { fileSize, kinds, scopes, statuses, type LibraryFile } from '~/lib/files'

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

function mimeIcon(row: LibraryFile): Component {
  const mime = row.mime_type.toLowerCase()
  const name = row.original_name.toLowerCase()
  if (mime.startsWith('image/')) return FileImage
  if (mime.startsWith('audio/')) return FileAudio
  if (mime.startsWith('video/')) return FileVideo
  if (
    mime.includes('spreadsheet') ||
    mime.includes('excel') ||
    mime === 'text/csv' ||
    /\.(xlsx?|csv|ods)$/.test(name)
  ) {
    return FileSpreadsheet
  }
  if (
    mime.includes('zip') ||
    mime.includes('tar') ||
    mime.includes('gzip') ||
    /\.(zip|7z|rar|tar|gz)$/.test(name)
  ) {
    return FileArchive
  }
  if (
    mime.includes('json') ||
    mime.includes('xml') ||
    mime.includes('javascript') ||
    /\.(json|xml|html|css|ts|js|md)$/.test(name)
  ) {
    return FileCode
  }
  if (
    mime.includes('pdf') ||
    mime.startsWith('text/') ||
    mime.includes('word') ||
    /\.(pdf|docx?|odt|txt|rtf)$/.test(name)
  ) {
    return FileText
  }
  return File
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
  <Card accent="pink" class="min-w-0 overflow-hidden rounded-2xl p-0">
    <div
      v-if="selectable && rows.length"
      class="flex flex-wrap items-center justify-between gap-2 border-b border-hairline/80 bg-surface-muted/40 px-4 py-2 text-xs text-muted-foreground"
    >
      <Checkbox
        :model-value="allSelected"
        :disabled="batchActive"
        class="min-h-8 text-xs font-medium text-foreground"
        aria-label="Alle geladenen Dateien auswählen"
        @update:model-value="emit('toggle-all', $event)"
      >
        {{ selectedCount ? `${selectedCount} / ${rows.length} ausgewählt` : 'Alle auswählen' }}
      </Checkbox>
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
          <Checkbox
            :model-value="selection.has(row.id)"
            :disabled="batchActive"
            :aria-label="`${row.original_name} auswählen`"
            class="min-h-11"
            @update:model-value="onCheckboxToggle(row)"
          />
        </div>
        <Button
          variant="ghost"
          shape="square"
          class="h-auto min-w-0 flex-1 justify-start gap-3 rounded-none p-4 text-left whitespace-normal"
          :class="selectable ? 'ps-2' : ''"
          :aria-pressed="selecting ? selection.has(row.id) : selectedId === row.id"
          :disabled="selecting && batchActive"
          @click="onRowClick($event, row)"
        >
          <Badge v-if="selecting && selection.has(row.id)">Ausgewählt</Badge>
          <component :is="mimeIcon(row)" v-else class="shrink-0 text-tone" aria-hidden="true" />
          <span class="grid min-w-0 flex-1 gap-1">
            <strong class="wrap-anywhere">{{ row.original_name }}</strong>
            <span class="text-xs font-normal text-muted-foreground"
              >{{ kinds[row.kind as keyof typeof kinds] ?? row.kind }} · {{ scopes[row.scope] }} ·
              {{ fileSize(row.size_bytes) }}</span
            >
            <span
              v-if="row.personal_folder || row.personal_tags?.length"
              class="text-xs font-normal wrap-anywhere"
              >{{ [row.personal_folder, ...(row.personal_tags ?? [])].filter(Boolean).join(' · ') }}</span
            >
          </span>
          <Badge v-if="row.status !== 'clean'" variant="secondary">{{
            statuses[row.status] ?? row.status
          }}</Badge>
          <ChevronRight class="shrink-0 text-muted-foreground" aria-hidden="true" />
        </Button>
        <div v-if="!selecting" class="flex shrink-0 items-center gap-0.5 pe-2">
          <Button
            v-if="canDownloadRow(row)"
            variant="ghost"
            size="icon-sm"
            shape="pill"
            class="text-muted-foreground hover:text-foreground"
            :aria-label="`${row.original_name} herunterladen`"
            title="Herunterladen"
            :disabled="batchActive"
            @click="emit('download', row)"
          >
            <Download aria-hidden="true" />
          </Button>
          <Popover
            v-if="hasRowDeleteActions(row)"
            :open="openMenuId === row.id"
            align="end"
            class="grid w-52 gap-1 p-2"
            @update:open="(value: boolean) => (openMenuId = value ? row.id : undefined)"
          >
            <template #trigger>
              <Button
                variant="ghost"
                size="icon-sm"
                shape="pill"
                class="text-muted-foreground hover:text-destructive"
                aria-label="Dateioptionen"
                title="Dateioptionen"
                :disabled="batchActive"
              >
                <Trash2 aria-hidden="true" />
              </Button>
            </template>
            <Button
              v-if="canSoftDelete(row)"
              variant="ghost"
              size="sm"
              class="w-full justify-start"
              :disabled="batchActive"
              @click="requestSoftDelete(row)"
            >
              <Trash2 aria-hidden="true" />Archivieren
            </Button>
            <Button
              v-if="canDeleteDocs"
              variant="ghost"
              size="sm"
              class="w-full justify-start text-destructive hover:bg-destructive/10 hover:text-destructive"
              :disabled="batchActive"
              @click="requestPermanentDelete(row)"
            >
              <Trash2 aria-hidden="true" />Endgültig löschen
            </Button>
          </Popover>
        </div>
      </li>
    </ul>
  </Card>
</template>
