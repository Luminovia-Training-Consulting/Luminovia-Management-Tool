<script setup lang="ts">
import type { TableColumn } from '@nuxt/ui'
import { computed, ref, shallowRef } from 'vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import { buildCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { AttendanceImportError } from '../../../shared/operations/table-csv'

export type GradeImportPreviewRow = {
  id: string
  name: string | null
  before: string | null
  after: string
}

const props = defineProps<{
  open: boolean
  title: string
  description: string
  headers: readonly string[]
  filePrefix: string
  templateRows: (includeScores: boolean) => string[][]
  disabled?: boolean
  busy?: boolean
  parseFile: (file: File) => Promise<GradeImportPreviewRow[]>
  commit: () => Promise<number | undefined>
}>()

const emit = defineEmits<{
  'update:open': [value: boolean]
  clear: []
}>()

const preview = shallowRef<GradeImportPreviewRow[]>([])
const parseError = ref('')
const importedCount = ref<number>()

const columns: TableColumn<GradeImportPreviewRow>[] = [
  { accessorKey: 'name', header: 'Teilnehmende Person' },
  { accessorKey: 'before', header: 'Aktuell' },
  { accessorKey: 'after', header: 'Neu' },
]

const canCommit = computed(() => preview.value.length > 0 && !props.busy && !props.disabled)

function downloadTemplate(includeScores: boolean) {
  const rows = props.templateRows(includeScores)
  const csv = buildCsv(props.headers, rows)
  saveBlob(new Blob([csv], { type: 'text/csv;charset=utf-8' }), `${props.filePrefix}.csv`)
}

async function onFileSelected(file: File) {
  parseError.value = ''
  importedCount.value = undefined
  preview.value = []
  try {
    preview.value = await props.parseFile(file)
    if (!preview.value.length) {
      parseError.value = 'Keine geänderten Bewertungen in der Datei gefunden.'
    }
  } catch (err) {
    if (err instanceof AttendanceImportError) {
      parseError.value = `Ungültige Zeile ${err.row}. Bitte Spalten, Version und Werte prüfen.`
    } else {
      parseError.value = 'Die Datei konnte nicht gelesen werden. Erlaubt sind CSV, XLSX und JSON.'
    }
  }
}

async function onCommit() {
  if (!canCommit.value) return
  parseError.value = ''
  const count = await props.commit()
  if (count !== undefined) {
    importedCount.value = count
    preview.value = []
    emit('clear')
    emit('update:open', false)
  }
}

function close() {
  if (props.busy) return
  preview.value = []
  parseError.value = ''
  importedCount.value = undefined
  emit('clear')
  emit('update:open', false)
}
</script>

<template>
  <UModal
    :open="open"
    :title="title"
    :description="description"
    :dismissible="!busy"
    @update:open="(value) => (value ? emit('update:open', true) : close())"
  >
    <template #body>
      <div class="grid min-w-0 gap-4 text-sm">
        <div class="flex flex-wrap gap-2">
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-download"
            class="rounded-full"
            :disabled="busy || disabled"
            @click="downloadTemplate(false)"
          >
            Leere Vorlage (CSV)
          </UButton>
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-file-spreadsheet"
            class="rounded-full"
            :disabled="busy || disabled"
            @click="downloadTemplate(true)"
          >
            Aktueller Stand (CSV)
          </UButton>
        </div>
        <PortalFilePicker
          label="Bewertungsdatei (CSV, XLSX, JSON)"
          accept=".csv,.xlsx,.json"
          :disabled="busy || disabled"
          @select="onFileSelected"
        />
        <UAlert v-if="parseError" color="error" variant="soft" role="alert" :description="parseError" />
        <UAlert
          v-if="importedCount !== undefined"
          color="success"
          variant="soft"
          role="status"
          :description="`${importedCount} Bewertung(en) übernommen.`"
        />
        <div v-if="preview.length" class="grid gap-2">
          <p class="text-xs font-medium text-muted">
            Vorschau ({{ preview.length }} Änderung{{ preview.length === 1 ? '' : 'en' }})
          </p>
          <UTable :data="preview" :columns="columns">
            <template #name-cell="{ row }">
              {{ row.original.name || row.original.id.slice(0, 8) }}
            </template>
            <template #before-cell="{ row }">
              {{ row.original.before ?? '—' }}
            </template>
            <template #after-cell="{ row }">
              <span class="font-medium">{{ row.original.after }}</span>
            </template>
          </UTable>
        </div>
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton color="neutral" variant="outline" :disabled="busy" @click="close">Abbrechen</UButton>
        <UButton
          color="primary"
          variant="solid"
          icon="i-lucide-upload"
          :loading="busy"
          :disabled="!canCommit"
          @click="onCommit"
        >
          Änderungen importieren
        </UButton>
      </div>
    </template>
  </UModal>
</template>
