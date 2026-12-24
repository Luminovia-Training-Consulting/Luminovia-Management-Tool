<script setup lang="ts">
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { ProfileFile } from '~/lib/profile'

defineProps<{
  files?: ProfileFile[]
  failed: boolean
  downloading: string
  downloadError: string
  deletable?: boolean
  deleting?: string
}>()
defineEmits<{ download: [file: ProfileFile]; remove: [file: ProfileFile]; retry: [] }>()
function statusLabel(status: string) {
  if (status === 'quarantined' || status === 'scanning') return 'Wird geprüft'
  if (status === 'rejected') return 'Abgelehnt'
  return 'Nicht verfügbar'
}
</script>
<template>
  <AsyncState v-if="failed" state="unavailable" @retry="$emit('retry')" />
  <AsyncState v-else-if="!files" state="loading" />
  <p v-else-if="!files.length" class="text-sm text-muted-foreground">Keine Dateien hinterlegt.</p>
  <ul v-else class="divide-y">
    <li v-for="file in files" :key="file.id" class="py-2">
      <div class="flex items-center gap-2">
        <UIcon name="i-lucide-file-text" class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
        <span class="min-w-0 flex-1 wrap-anywhere text-sm">{{ file.original_name }}</span>
        <UButton
          v-if="file.status === 'clean' && file.current_version_id"
          color="neutral"
          variant="outline"
          size="sm"
          square
          icon="i-lucide-download"
          class="min-h-11 size-11"
          :aria-label="file.original_name + ' herunterladen'"
          :disabled="!!downloading"
          @click="$emit('download', file)"
        />
        <UBadge v-else color="neutral" variant="soft">{{ statusLabel(file.status) }}</UBadge>
        <UButton
          v-if="deletable"
          color="error"
          variant="ghost"
          size="sm"
          square
          icon="i-lucide-trash-2"
          class="min-h-11 size-11"
          :aria-label="file.original_name + ' löschen'"
          :disabled="!!deleting || !!downloading"
          @click="$emit('remove', file)"
        />
      </div>
      <p v-if="downloadError === file.id" class="mt-2 text-sm text-danger" role="alert">
        Download fehlgeschlagen. Aktualisiere die Dateiliste und versuche es erneut.
      </p>
    </li>
  </ul>
</template>
