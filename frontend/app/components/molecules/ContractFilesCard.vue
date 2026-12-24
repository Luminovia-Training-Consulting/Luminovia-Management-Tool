<script setup lang="ts">
import { ref, watch } from 'vue'
import ContractUpload from '~/components/molecules/ContractUpload.vue'
import type { ContractFile } from '~/lib/contracts'
import { portalCardClass } from '~/lib/tones'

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
  color: 'success' | 'warning' | 'error' | 'neutral'
  variant: 'subtle' | 'outline'
} {
  if (status === 'clean') return { label: 'Geprüft', color: 'success', variant: 'subtle' }
  if (status === 'pending' || status === 'scanning' || status === 'quarantined') {
    return {
      label: status === 'quarantined' ? 'Quarantäne' : 'In Prüfung',
      color: 'warning',
      variant: 'subtle',
    }
  }
  if (status === 'infected' || status === 'rejected' || status === 'failed') {
    return {
      label: status === 'failed' ? 'Fehlgeschlagen' : 'Abgelehnt',
      color: 'error',
      variant: 'subtle',
    }
  }
  return { label: status, color: 'neutral', variant: 'outline' }
}

function confirmRemove(file: ContractFile) {
  confirmingId.value = ''
  emit('removeFile', file)
}
</script>
<template>
  <UCard :class="portalCardClass({ accent: 'yellow' })">
    <div class="grid min-w-0 gap-3 text-sm">
      <h3 class="font-display font-semibold">Meine Vertragsdateien</h3>
      <ContractUpload
        :busy="busy"
        :reset-key="uploadResetKey"
        @upload="(file, request) => emit('upload', file, request)"
      />
      <p v-if="!files.length" class="text-muted-foreground">Noch keine Vertragsdateien hochgeladen.</p>
      <div v-for="file in files" :key="file.id" class="flex flex-wrap items-center gap-2">
        <UButton
          class="min-w-0 flex-1 justify-start rounded-full whitespace-normal wrap-anywhere"
          color="neutral"
          variant="outline"
          :disabled="busy || file.status !== 'clean' || !file.current_version_id"
          @click="emit('downloadFile', file)"
          >{{ file.original_name }}</UButton
        >
        <UBadge
          :color="scanBadge(file.status).color"
          :variant="scanBadge(file.status).variant"
          class="shrink-0"
        >
          {{ scanBadge(file.status).label }}
        </UBadge>
        <template v-if="deletable">
          <template v-if="confirmingId === file.id">
            <UButton
              size="sm"
              color="error"
              variant="solid"
              class="rounded-full"
              :disabled="busy"
              @click="confirmRemove(file)"
            >
              Löschen bestätigen
            </UButton>
            <UButton
              size="sm"
              color="neutral"
              variant="ghost"
              class="rounded-full"
              :disabled="busy"
              @click="confirmingId = ''"
              >Abbrechen</UButton
            >
          </template>
          <UButton
            v-else
            size="sm"
            square
            color="neutral"
            variant="outline"
            icon="i-lucide-trash-2"
            class="shrink-0 justify-center rounded-full border-danger/35 text-danger hover:border-danger/60 hover:bg-danger/10 hover:text-danger"
            :aria-label="file.original_name + ' löschen'"
            :disabled="busy"
            @click="confirmingId = file.id"
          />
        </template>
      </div>
    </div>
  </UCard>
</template>
