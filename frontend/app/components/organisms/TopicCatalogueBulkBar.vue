<script setup lang="ts">
defineProps<{
  selectedCount: number
  displayedCount: number
  selectedActiveCount: number
  selectedArchivedCount: number
  archived: boolean
  canAssign: boolean
  canDelete: boolean
  busy: boolean
}>()

const emit = defineEmits<{
  selectAll: []
  clear: []
  exportCsv: []
  exportJson: []
  assign: []
  archive: []
  restore: []
  delete: []
}>()
</script>

<template>
  <div
    class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
    role="region"
    aria-label="Sammelaktionen für Themen"
  >
    <span class="font-medium tabular-nums">{{ selectedCount }} ausgewählt</span>
    <UButton
      type="button"
      size="sm"
      color="neutral"
      variant="outline"
      class="rounded-full"
      :disabled="busy || selectedCount === displayedCount"
      @click="emit('selectAll')"
    >
      Alle auswählen
    </UButton>
    <UButton
      v-if="selectedCount"
      type="button"
      size="sm"
      color="neutral"
      variant="ghost"
      class="rounded-full"
      :disabled="busy"
      @click="emit('clear')"
    >
      Auswahl aufheben
    </UButton>
    <template v-if="selectedCount">
      <UButton
        type="button"
        size="sm"
        color="neutral"
        variant="outline"
        icon="i-lucide-download"
        class="rounded-full"
        :disabled="busy"
        @click="emit('exportCsv')"
      >
        Auswahl CSV ({{ selectedCount }})
      </UButton>
      <UButton
        type="button"
        size="sm"
        color="neutral"
        variant="outline"
        icon="i-lucide-file-json"
        class="rounded-full"
        :disabled="busy"
        @click="emit('exportJson')"
      >
        Auswahl JSON ({{ selectedCount }})
      </UButton>
      <UButton
        v-if="canAssign"
        type="button"
        size="sm"
        color="neutral"
        variant="outline"
        icon="i-lucide-user-plus"
        class="rounded-full"
        :disabled="busy || !selectedActiveCount"
        @click="emit('assign')"
      >
        Dozent:in zuordnen ({{ selectedActiveCount }})
      </UButton>
      <UButton
        type="button"
        size="sm"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="busy || !selectedActiveCount"
        @click="emit('archive')"
      >
        Archivieren ({{ selectedActiveCount }})
      </UButton>
      <UButton
        v-if="archived"
        type="button"
        size="sm"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="busy || !selectedArchivedCount"
        @click="emit('restore')"
      >
        Wiederherstellen ({{ selectedArchivedCount }})
      </UButton>
      <UButton
        v-if="canDelete"
        type="button"
        size="sm"
        color="error"
        variant="solid"
        class="rounded-full"
        :disabled="busy"
        @click="emit('delete')"
      >
        Endgültig löschen ({{ selectedCount }})
      </UButton>
    </template>
  </div>
</template>
