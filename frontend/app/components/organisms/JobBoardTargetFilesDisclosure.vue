<script setup lang="ts">
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FileList from '~/components/organisms/FileList.vue'
import { acceptedFiles } from '~/lib/document-upload'
import type { LibraryFile } from '~/lib/files'
import type { PortalSelectItem } from '~/lib/select-items'

defineProps<{
  open: boolean
  jobId: string
  filesNotice: string
  filesError: string
  filesLoading: boolean
  jobFiles: LibraryFile[]
  emptySelection: ReadonlySet<string>
  canManage: boolean
  uploadScope: 'job_before' | 'job_after'
  uploadScopeItems: PortalSelectItem[]
  uploadBusy: boolean
  uploadFile: File | undefined
}>()

const emit = defineEmits<{
  toggle: [isOpen: boolean]
  download: [item: LibraryFile]
  uploadScopeChange: [value: unknown]
  selectFile: [file: File]
  submitFile: [jobId: string]
}>()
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
      <UAlert v-if="filesNotice" color="success" variant="subtle" role="status" :title="filesNotice" />
      <UAlert v-if="filesError" color="error" variant="subtle" role="alert" :title="filesError" />
      <AsyncState v-if="filesLoading" state="loading" />
      <FileList
        v-else-if="jobFiles.length"
        :rows="jobFiles"
        :selecting="false"
        :selection="emptySelection"
        :batch-active="false"
        @inspect="emit('download', $event)"
      />
      <AsyncState v-else state="empty" message="Keine Auftragsdateien vorhanden." />
      <div v-if="canManage" class="grid gap-2 rounded-lg border border-hairline bg-surface-muted/40 p-3">
        <label class="grid gap-1 text-xs font-medium text-muted">
          Sichtbarkeit für neuen Upload
          <USelect
            :model-value="uploadScope"
            :items="uploadScopeItems"
            value-key="value"
            label-key="label"
            class="w-full"
            :disabled="uploadBusy"
            @update:model-value="emit('uploadScopeChange', $event)"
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
          <UButton size="sm" class="rounded-full" :disabled="uploadBusy" @click="emit('submitFile', jobId)">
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
