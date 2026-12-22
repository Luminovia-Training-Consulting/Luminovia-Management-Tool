<script setup lang="ts">
import { Download, FileText, Trash2 } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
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
        <FileText class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
        <span class="min-w-0 flex-1 wrap-anywhere text-sm">{{ file.original_name }}</span>
        <Button
          v-if="file.status === 'clean' && file.current_version_id"
          variant="outline"
          size="icon"
          :aria-label="file.original_name + ' herunterladen'"
          :disabled="!!downloading"
          @click="$emit('download', file)"
        >
          <Download aria-hidden="true" />
        </Button>
        <Badge v-else variant="secondary">{{ statusLabel(file.status) }}</Badge>
        <Button
          v-if="deletable"
          variant="ghost"
          size="icon"
          class="text-danger hover:bg-danger/10 hover:text-danger"
          :aria-label="file.original_name + ' löschen'"
          :disabled="!!deleting || !!downloading"
          @click="$emit('remove', file)"
        >
          <Trash2 aria-hidden="true" />
        </Button>
      </div>
      <p v-if="downloadError === file.id" class="mt-2 text-sm text-danger" role="alert">
        Download fehlgeschlagen. Aktualisiere die Dateiliste und versuche es erneut.
      </p>
    </li>
  </ul>
</template>
