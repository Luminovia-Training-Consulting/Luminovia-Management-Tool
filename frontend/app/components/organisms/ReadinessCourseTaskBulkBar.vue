<script setup lang="ts">
import type { ReadinessTaskStatus } from '~/lib/course-readiness'

defineProps<{
  canManage: boolean
  busy: boolean
  taskBulkBusy: boolean
  hasWarning: boolean
  selectedCount: number
  bulkOpenCount: number
  bulkDoneCount: number
  bulkCancellableCount: number
  bulkArchivableCount: number
  confirmArchive: boolean
}>()

const emit = defineEmits<{
  'update:confirmArchive': [value: boolean]
  selectAll: []
  bulkStatus: [status: ReadinessTaskStatus]
  bulkArchive: []
  clearSelection: []
}>()
</script>

<template>
  <div
    role="region"
    aria-label="Mehrfachauswahl für Aufgaben"
    class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-primary/30 bg-surface-muted/40 px-3 py-2"
  >
    <span class="text-xs font-semibold tabular-nums">{{ selectedCount }} ausgewählt</span>
    <div class="flex flex-wrap items-center gap-2">
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="min-h-9 rounded-full"
        :disabled="busy || taskBulkBusy || hasWarning"
        @click="emit('selectAll')"
      >
        Alle auswählen
      </UButton>
      <UButton
        type="button"
        color="primary"
        variant="soft"
        size="sm"
        class="min-h-9 rounded-full"
        :disabled="busy || taskBulkBusy || hasWarning || !bulkOpenCount"
        @click="emit('bulkStatus', 'prepared')"
      >
        Vorbereitet ({{ bulkOpenCount }})
      </UButton>
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="min-h-9 rounded-full"
        :disabled="busy || taskBulkBusy || hasWarning || !bulkDoneCount"
        @click="emit('bulkStatus', 'open')"
      >
        Nicht vorbereitet ({{ bulkDoneCount }})
      </UButton>
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="min-h-9 rounded-full"
        :disabled="busy || taskBulkBusy || hasWarning || !bulkCancellableCount"
        @click="emit('bulkStatus', 'cancelled')"
      >
        Abgebrochen ({{ bulkCancellableCount }})
      </UButton>
      <template v-if="canManage">
        <template v-if="confirmArchive && bulkArchivableCount">
          <UButton
            type="button"
            color="error"
            variant="solid"
            size="sm"
            class="min-h-9 rounded-full"
            :disabled="busy || taskBulkBusy || hasWarning"
            @click="emit('bulkArchive')"
          >
            Archivieren bestätigen ({{ bulkArchivableCount }})
          </UButton>
          <UButton
            type="button"
            color="neutral"
            variant="ghost"
            size="sm"
            class="min-h-9 rounded-full"
            :disabled="busy || taskBulkBusy"
            @click="emit('update:confirmArchive', false)"
          >
            Abbrechen
          </UButton>
        </template>
        <UButton
          v-else
          type="button"
          color="error"
          variant="outline"
          size="sm"
          class="min-h-9 rounded-full"
          :disabled="busy || taskBulkBusy || hasWarning || !bulkArchivableCount"
          @click="emit('update:confirmArchive', true)"
        >
          Archivieren ({{ bulkArchivableCount }})
        </UButton>
      </template>
      <UButton
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        class="min-h-9 rounded-full"
        :disabled="busy || taskBulkBusy || !selectedCount"
        @click="emit('clearSelection')"
      >
        Auswahl leeren
      </UButton>
    </div>
  </div>
</template>
