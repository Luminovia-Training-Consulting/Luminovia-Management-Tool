<script setup lang="ts">
import type { Offer } from '~/lib/job-board'
import { jobStatus } from '~/lib/jobs'

defineProps<{
  bulkDialog: 'draft' | 'published' | 'archived' | undefined
  bulkDuplicateOpen: boolean
  busy: boolean
  activeBulkTargets: Offer[]
  bulkSkippedCount: number
  selectedOffers: Offer[]
}>()

const emit = defineEmits<{
  closeBulkDialog: []
  confirmBulkAction: []
  closeBulkDuplicate: []
  confirmBulkDuplicate: []
}>()
</script>
<template>
  <UModal
    :open="!!bulkDialog"
    :dismissible="!busy"
    :close="!busy"
    :title="
      bulkDialog === 'published'
        ? 'Entwürfe veröffentlichen'
        : bulkDialog === 'draft'
          ? 'Auf Entwurf zurücksetzen'
          : 'Aufträge archivieren'
    "
    :description="bulkDialog ? 'Zielstatus: ' + jobStatus[bulkDialog] : undefined"
    @update:open="!$event && !busy && emit('closeBulkDialog')"
  >
    <template #body>
      <div v-if="bulkDialog" class="space-y-3 text-sm">
        <p>
          <strong>{{ activeBulkTargets.length }}</strong>
          {{ activeBulkTargets.length === 1 ? 'Auftrag wird' : 'Aufträge werden' }} auf
          <strong>„{{ jobStatus[bulkDialog] }}“</strong> gesetzt.
        </p>
        <p v-if="bulkSkippedCount > 0" class="text-xs text-muted-foreground">
          {{ bulkSkippedCount }}
          {{ bulkSkippedCount === 1 ? 'ausgewählter Auftrag wird' : 'ausgewählte Aufträge werden' }}
          übersprungen (nicht änderbar oder bereits im unpassenden Status).
        </p>
        <ul
          class="max-h-48 space-y-1 overflow-y-auto rounded-lg border border-hairline/70 bg-surface-muted/40 p-3 text-xs"
        >
          <li v-for="offer in activeBulkTargets.slice(0, 8)" :key="offer.id" class="truncate">
            {{ offer.title }}
          </li>
          <li v-if="activeBulkTargets.length > 8" class="text-muted-foreground">
            + {{ activeBulkTargets.length - 8 }} weitere
          </li>
        </ul>
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          :disabled="busy"
          label="Abbrechen"
          @click="emit('closeBulkDialog')"
        />
        <UButton
          type="button"
          color="primary"
          variant="solid"
          :disabled="busy || !activeBulkTargets.length"
          :label="
            bulkDialog === 'published'
              ? 'Entwürfe veröffentlichen'
              : bulkDialog === 'draft'
                ? 'Auf Entwurf setzen'
                : 'Aufträge archivieren'
          "
          @click="emit('confirmBulkAction')"
        />
      </div>
    </template>
  </UModal>
  <UModal
    :open="bulkDuplicateOpen"
    :dismissible="!busy"
    :close="!busy"
    title="Aufträge duplizieren"
    :description="`${selectedOffers.length} ausgewählte Aufträge werden als Entwurf dupliziert.`"
    @update:open="!$event && !busy && emit('closeBulkDuplicate')"
  >
    <template #body>
      <div class="space-y-3 text-sm">
        <p>
          <strong>{{ selectedOffers.length }}</strong>
          {{ selectedOffers.length === 1 ? 'Auftrag wird' : 'Aufträge werden' }} dupliziert.
        </p>
        <ul
          class="max-h-48 space-y-1 overflow-y-auto rounded-lg border border-hairline/70 bg-surface-muted/40 p-3 text-xs"
        >
          <li v-for="offer in selectedOffers.slice(0, 8)" :key="offer.id" class="truncate">
            {{ offer.title }}
          </li>
          <li v-if="selectedOffers.length > 8" class="text-muted-foreground">
            + {{ selectedOffers.length - 8 }} weitere
          </li>
        </ul>
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          :disabled="busy"
          label="Abbrechen"
          @click="emit('closeBulkDuplicate')"
        />
        <UButton
          type="button"
          color="primary"
          variant="solid"
          :disabled="busy || !selectedOffers.length"
          label="Duplizieren bestätigen"
          @click="emit('confirmBulkDuplicate')"
        />
      </div>
    </template>
  </UModal>
</template>
