<script setup lang="ts">
import type { AvailabilityKind } from '~/lib/availability'

defineProps<{
  selectedCount: number
  unsharedCount: number
  sharedCount: number
  availableCount: number
  unavailableCount: number
  busy: boolean
  confirmDelete: boolean
}>()

const emit = defineEmits<{
  'select-all': []
  'bulk-share': [share: boolean]
  'bulk-kind': [kind: AvailabilityKind]
  'export-selected': []
  'request-delete': []
  'confirm-delete': []
  'cancel-delete': []
  'clear-selection': []
}>()
</script>

<template>
  <div
    role="region"
    aria-label="Mehrfachauswahl-Aktionen"
    class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-primary/30 bg-surface-muted/40 px-3 py-2"
  >
    <span class="text-xs font-semibold tabular-nums">{{ selectedCount }} ausgewählt</span>
    <div class="flex flex-wrap items-center gap-2">
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="busy"
        @click="emit('select-all')"
      >
        Alle auswählen
      </UButton>
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="busy || unsharedCount === 0"
        @click="emit('bulk-share', true)"
      >
        Freigeben ({{ unsharedCount }})
      </UButton>
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="busy || sharedCount === 0"
        @click="emit('bulk-share', false)"
      >
        Privat setzen ({{ sharedCount }})
      </UButton>
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="busy || unavailableCount === 0"
        @click="emit('bulk-kind', 'available')"
      >
        Verfügbar ({{ unavailableCount }})
      </UButton>
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="busy || availableCount === 0"
        @click="emit('bulk-kind', 'unavailable')"
      >
        Blockiert ({{ availableCount }})
      </UButton>
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-download"
        class="rounded-full"
        :disabled="busy || selectedCount === 0"
        @click="emit('export-selected')"
      >
        Auswahl CSV ({{ selectedCount }})
      </UButton>
      <template v-if="confirmDelete && selectedCount > 0">
        <UButton
          type="button"
          color="error"
          variant="solid"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="emit('confirm-delete')"
        >
          {{ selectedCount }} wirklich löschen
        </UButton>
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="emit('cancel-delete')"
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
        icon="i-lucide-trash-2"
        class="rounded-full"
        :disabled="busy || selectedCount === 0"
        @click="emit('request-delete')"
      >
        Löschen ({{ selectedCount }})
      </UButton>
      <UButton
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        class="rounded-full"
        :disabled="busy || selectedCount === 0"
        @click="emit('clear-selection')"
      >
        Auswahl leeren
      </UButton>
    </div>
  </div>
</template>
