<script setup lang="ts">
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FileList from '~/components/organisms/FileList.vue'
import type { LibraryFile } from '~/lib/files'
import type { PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  hasJobs: boolean
  multipleJobs: boolean
  fileJobItems: PortalSelectItem[]
  jobFiles: LibraryFile[]
  loading: boolean
  notice: string
  error: string
  emptySelection: ReadonlySet<string>
}>()

const fileJobId = defineModel<string>('fileJobId', { required: true })
const uploadOpen = defineModel<boolean>('uploadOpen', { required: true })

const emit = defineEmits<{
  inspect: [item: LibraryFile]
  toggleUpload: [open: boolean]
}>()
</script>

<template>
  <UCard
    :class="[portalCardClass({ accent: 'blue' }), 'min-w-0 rounded-2xl']"
    :ui="{ body: 'grid min-w-0 gap-4 p-4' }"
  >
    <div class="grid gap-1">
      <h3 class="font-display text-base font-bold tracking-tight">Kurs-Dokumente &amp; Upload</h3>
      <UAlert
        color="info"
        variant="soft"
        role="status"
        description="Das LMS ist für diese Installation deaktiviert. Kurs- und Auftragsdokumente sowie der Upload bleiben hier verfügbar."
      />
    </div>
    <label v-if="multipleJobs" class="grid gap-1 text-xs font-medium text-muted">
      Auftrag auswählen
      <USelect
        :model-value="fileJobId"
        :items="fileJobItems"
        value-key="value"
        label-key="label"
        class="w-full"
        @update:model-value="fileJobId = String($event ?? '')"
      />
    </label>
    <UAlert v-if="notice" color="success" variant="soft" role="status" :description="notice" />
    <UAlert v-if="error" color="error" variant="soft" role="alert" :description="error" />
    <AsyncState v-if="loading" state="loading" variant="rows" :count="3" />
    <FileList
      v-else-if="jobFiles.length"
      :rows="jobFiles"
      :selecting="false"
      :selection="emptySelection"
      :batch-active="false"
      @inspect="emit('inspect', $event)"
    />
    <AsyncState
      v-else
      state="empty"
      :message="
        hasJobs
          ? 'Keine Kurs- oder Auftragsdokumente hinterlegt.'
          : 'Noch kein Auftrag mit Dokumenten verknüpft.'
      "
    />
    <PortalDisclosure
      :open="uploadOpen"
      label="Datei hochladen"
      content-class="grid gap-3 pt-2"
      @toggle="
        (open) => {
          uploadOpen = open
          emit('toggleUpload', open)
        }
      "
    >
      <slot name="upload" />
    </PortalDisclosure>
    <div class="flex flex-wrap gap-2">
      <UButton to="/files" color="neutral" variant="outline" icon="i-lucide-folder-open" class="rounded-full">
        Dateien &amp; Kursunterlagen öffnen
      </UButton>
    </div>
  </UCard>
</template>
