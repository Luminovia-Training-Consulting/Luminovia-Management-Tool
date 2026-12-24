<script setup lang="ts">
import { portalCardClass } from '~/lib/tones'

defineProps<{
  busy: boolean
  selectedCount: number
  selectedOffersCount: number
  selectableVisibleCount: number
  bulkPublishCount: number
  bulkDraftCount: number
  bulkArchiveCount: number
  bulkDeleteCount: number
  canBulkDeleteJobs: boolean
}>()

const emit = defineEmits<{
  selectAllVisible: []
  openBulkDialog: [target: 'draft' | 'published' | 'archived']
  openBulkDuplicate: []
  exportSelectedCsv: []
  openBulkDelete: []
  clearSelection: []
}>()
</script>
<template>
  <UCard
    role="region"
    aria-label="Mehrfachauswahl-Aktionen"
    :class="[portalCardClass(), 'border-primary/30 shadow-xs ring-0']"
    :ui="{ body: 'flex flex-wrap items-center justify-between gap-3 px-4 py-3 sm:px-4 sm:py-3' }"
  >
    <span class="text-sm font-semibold tabular-nums">
      {{ selectedCount }} {{ selectedCount === 1 ? 'Auftrag' : 'Aufträge' }} ausgewählt
    </span>
    <div class="flex flex-wrap items-center gap-2">
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="busy || !selectableVisibleCount"
        label="Alle sichtbaren auswählen"
        @click="emit('selectAllVisible')"
      />
      <UButton
        type="button"
        color="primary"
        variant="solid"
        size="sm"
        class="rounded-full"
        :disabled="busy || !bulkPublishCount"
        :label="`Entwürfe veröffentlichen (${bulkPublishCount})`"
        @click="emit('openBulkDialog', 'published')"
      />
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="busy || !bulkDraftCount"
        :label="`Auf Entwurf setzen (${bulkDraftCount})`"
        @click="emit('openBulkDialog', 'draft')"
      />
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="busy || !bulkArchiveCount"
        :label="`Archivieren (${bulkArchiveCount})`"
        @click="emit('openBulkDialog', 'archived')"
      />
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-copy"
        class="rounded-full"
        :disabled="busy || !selectedOffersCount"
        :label="`Duplizieren (${selectedOffersCount})`"
        @click="emit('openBulkDuplicate')"
      />
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-download"
        class="rounded-full"
        :disabled="busy || !selectedOffersCount"
        :label="`Auswahl CSV (${selectedOffersCount})`"
        @click="emit('exportSelectedCsv')"
      />
      <UButton
        v-if="canBulkDeleteJobs"
        type="button"
        color="error"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="busy || !bulkDeleteCount"
        :label="`Endgültig löschen (${bulkDeleteCount})`"
        @click="emit('openBulkDelete')"
      />
      <UButton
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        class="rounded-full"
        :disabled="busy || selectedCount === 0"
        label="Auswahl leeren"
        @click="emit('clearSelection')"
      />
    </div>
  </UCard>
</template>
