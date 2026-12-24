<script setup lang="ts">
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FileList from '~/components/organisms/FileList.vue'
import { acceptedFiles } from '~/lib/document-upload'
import { scopes, type LibraryFile } from '~/lib/files'

defineProps<{
  open: boolean
  files: LibraryFile[]
  loading: boolean
  error: string
  notice: string
  canManage: boolean
  uploadScope: 'job_before' | 'job_after'
  uploadFile?: File
  uploadBusy: boolean
}>()

const emit = defineEmits<{
  toggle: [open: boolean]
  download: [item: LibraryFile]
  updateUploadScope: [scope: 'job_before' | 'job_after']
  selectFile: [file: File]
  upload: []
}>()

const emptySelection: ReadonlySet<string> = new Set()
const uploadScopeItems: Array<{ label: string; value: 'job_before' | 'job_after' }> = [
  { label: scopes.job_before, value: 'job_before' },
  { label: scopes.job_after, value: 'job_after' },
]

function onUploadScopeChange(next: unknown) {
  if (next === 'job_before' || next === 'job_after') emit('updateUploadScope', next)
}
</script>

<template>
  <PortalDisclosure
    :open="open"
    label="Auftragsdateien"
    class="rounded-lg text-sm"
    content-class="grid gap-3 pt-2"
    @toggle="emit('toggle', $event)"
  >
    <template v-if="open">
      <UAlert v-if="notice" color="success" variant="subtle" role="status" :description="notice" />
      <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
      <AsyncState v-if="loading" state="loading" />
      <FileList
        v-else-if="files.length"
        :rows="files"
        :selecting="false"
        :selection="emptySelection"
        :batch-active="false"
        @inspect="emit('download', $event)"
      />
      <AsyncState v-else state="empty" message="Keine Auftragsdateien vorhanden." />
      <div v-if="canManage" class="grid gap-2 rounded-lg border border-hairline bg-surface-muted/40 p-3">
        <label class="grid gap-1 text-xs font-medium text-muted-foreground">
          Sichtbarkeit für neuen Upload
          <USelect
            :model-value="uploadScope"
            :items="uploadScopeItems"
            value-key="value"
            label-key="label"
            :disabled="uploadBusy"
            @update:model-value="onUploadScopeChange"
          />
        </label>
        <PortalFilePicker
          label="Auftragsdatei auswählen"
          :accept="acceptedFiles"
          :disabled="uploadBusy"
          @select="emit('selectFile', $event)"
        />
        <div v-if="uploadFile" class="flex flex-wrap items-center justify-between gap-2 text-xs">
          <span class="min-w-0 truncate font-medium">{{ uploadFile.name }}</span>
          <UButton
            color="primary"
            variant="solid"
            size="sm"
            class="rounded-full"
            :disabled="uploadBusy"
            @click="emit('upload')"
          >
            {{ uploadBusy ? 'Wird hochgeladen …' : 'Hochladen' }}
          </UButton>
        </div>
      </div>
      <UButton
        to="/files"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-folder-open"
        class="justify-self-start rounded-full"
      >
        Dateibereich öffnen
      </UButton>
    </template>
  </PortalDisclosure>
</template>
