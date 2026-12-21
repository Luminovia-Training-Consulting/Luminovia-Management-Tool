<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import {
  eligibleImportAttempts,
  parseReviewImport,
  reviewImportCsvTemplate,
  type ReviewImportRow,
  type Task,
} from '~/lib/course-assignments'
import { saveBlob } from '~/lib/document-download'
import Button from '~/components/ui/Button.vue'
import FilePicker from '~/components/ui/FilePicker.vue'

const props = defineProps<{
  roomId: string
  task: Task
  actorId: string
  disabled: boolean
  error: string
  notice: string
  resetKey: string
}>()

const emit = defineEmits<{
  import: [rows: ReviewImportRow[]]
  'update:error': [message: string]
  'update:notice': [message: string]
}>()

const importRows = shallowRef<ReviewImportRow[]>()
const importFileName = ref('')

const eligibleCount = computed(() => eligibleImportAttempts(props.task, props.actorId).length)

function clearLocal() {
  importRows.value = undefined
  importFileName.value = ''
  emit('update:error', '')
  emit('update:notice', '')
}

watch(() => props.resetKey, clearLocal)

function downloadTemplate() {
  const csv = reviewImportCsvTemplate(props.roomId, props.task, props.actorId)
  saveBlob(
    new Blob([csv], { type: 'text/csv;charset=utf-8' }),
    `assignment-grades-${props.task.assignment_id}.csv`,
  )
}

async function loadImportFile(file: File) {
  clearLocal()
  importFileName.value = file.name
  try {
    const raw = await file.text()
    const rows = parseReviewImport(raw, props.roomId, props.task, props.actorId)
    if (!rows.length) {
      emit('update:error', 'Keine geänderten oder importierbaren Bewertungen in der Datei gefunden.')
      return
    }
    importRows.value = rows
  } catch {
    emit(
      'update:error',
      'Importdatei ungültig. Prüfe Format (CSV/JSON), IDs, Bewertungsraster-Version, Review-Version und Punktzahlen.',
    )
  }
}

function submitImport() {
  if (!importRows.value?.length) return
  emit('import', importRows.value)
}

defineExpose({
  clearRows() {
    importRows.value = undefined
  },
})
</script>

<template>
  <details class="rounded-lg border p-3">
    <summary class="cursor-pointer font-semibold">Bewertungen importieren (CSV/JSON)</summary>
    <div class="mt-3 grid min-w-0 gap-3">
      <p class="text-xs text-muted-foreground">
        Importiert maximal 25 Bewertungsentwürfe für diese Seite ({{ eligibleCount }} geeignet).
      </p>
      <div class="flex flex-wrap gap-2">
        <Button
          variant="outline"
          size="sm"
          :disabled="disabled || !eligibleCount"
          @click="downloadTemplate"
          >CSV-Vorlage laden</Button
        >
      </div>
      <FilePicker
        label="CSV- oder JSON-Datei für Bewertungsimport auswählen"
        accept=".csv,.json,text/csv,application/json"
        :disabled="disabled || !eligibleCount"
        @select="loadImportFile"
      />
      <p v-if="importFileName" class="text-xs text-muted-foreground wrap-anywhere">{{ importFileName }}</p>
      <p v-if="error" role="alert" class="text-danger">{{ error }}</p>
      <p v-if="notice" role="status" class="text-success">{{ notice }}</p>
      <template v-if="importRows?.length">
        <p class="text-xs">{{ importRows.length }} Bewertung(en) geprüft und bereit zum Import.</p>
        <Button size="sm" class="justify-self-start" :disabled="disabled" @click="submitImport"
          >Bewertungen importieren</Button
        >
      </template>
    </div>
  </details>
</template>
