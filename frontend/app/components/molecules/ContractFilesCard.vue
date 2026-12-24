<script setup lang="ts">
import { Trash2 } from 'lucide-vue-next'
import { ref, watch } from 'vue'
import ContractUpload from '~/components/molecules/ContractUpload.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import type { ContractFile } from '~/lib/contracts'

const props = defineProps<{
  files: ContractFile[]
  busy: boolean
  deletable?: boolean
  uploadResetKey?: number
}>()
const emit = defineEmits<{
  upload: [file: File, request: string]
  downloadFile: [file: ContractFile]
  removeFile: [file: ContractFile]
}>()

const confirmingId = ref('')
watch(
  () => props.files,
  () => {
    confirmingId.value = ''
  },
)

function scanBadge(status: string): {
  label: string
  variant: 'success' | 'warning' | 'destructive' | 'neutral'
} {
  if (status === 'clean') return { label: 'Geprüft', variant: 'success' }
  if (status === 'pending' || status === 'scanning' || status === 'quarantined') {
    return {
      label: status === 'quarantined' ? 'Quarantäne' : 'In Prüfung',
      variant: 'warning',
    }
  }
  if (status === 'infected' || status === 'rejected' || status === 'failed') {
    return {
      label: status === 'failed' ? 'Fehlgeschlagen' : 'Abgelehnt',
      variant: 'destructive',
    }
  }
  return { label: status, variant: 'neutral' }
}

function confirmRemove(file: ContractFile) {
  confirmingId.value = ''
  emit('removeFile', file)
}
</script>
<template>
  <Card accent="yellow" class="grid min-w-0 gap-3 rounded-2xl text-sm">
    <h3 class="font-display font-semibold">Meine Vertragsdateien</h3>
    <ContractUpload
      :busy="busy"
      :reset-key="uploadResetKey"
      @upload="(file, request) => emit('upload', file, request)"
    />
    <p v-if="!files.length" class="text-muted-foreground">Noch keine Vertragsdateien hochgeladen.</p>
    <div v-for="file in files" :key="file.id" class="flex flex-wrap items-center gap-2">
      <Button
        class="min-w-0 flex-1 justify-start whitespace-normal wrap-anywhere"
        variant="outline"
        shape="pill"
        :disabled="busy || file.status !== 'clean' || !file.current_version_id"
        @click="emit('downloadFile', file)"
        >{{ file.original_name }}</Button
      >
      <Badge :variant="scanBadge(file.status).variant" class="shrink-0">
        {{ scanBadge(file.status).label }}
      </Badge>
      <template v-if="deletable">
        <template v-if="confirmingId === file.id">
          <Button size="sm" shape="pill" variant="destructive" :disabled="busy" @click="confirmRemove(file)">
            Löschen bestätigen
          </Button>
          <Button size="sm" shape="pill" variant="ghost" :disabled="busy" @click="confirmingId = ''"
            >Abbrechen</Button
          >
        </template>
        <Button
          v-else
          size="icon"
          shape="pill"
          variant="outline"
          class="shrink-0 border-danger/35 text-danger hover:border-danger/60 hover:bg-danger/10 hover:text-danger"
          :aria-label="file.original_name + ' löschen'"
          :disabled="busy"
          @click="confirmingId = file.id"
        >
          <Trash2 aria-hidden="true" />
        </Button>
      </template>
    </div>
  </Card>
</template>
