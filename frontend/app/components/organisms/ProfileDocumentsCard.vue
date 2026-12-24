<script setup lang="ts">
import ProfileFileList from '~/components/molecules/ProfileFileList.vue'
import ProfileUpload from '~/components/molecules/ProfileUpload.vue'
import type { ProfileFile } from '~/lib/profile'
import { portalCardClass, type Tone } from '~/lib/tones'

withDefaults(
  defineProps<{
    label: string
    accent?: Tone
    files?: ProfileFile[]
    failed: boolean
    refreshDisabled: boolean
    uploadDisabled: boolean
    busy: boolean
    uploadError: string
    uploadNotice: string
    downloading: string
    downloadError: string
    deletable?: boolean
    deleting?: string
  }>(),
  { accent: 'mint' },
)

defineEmits<{
  refresh: []
  'clear-upload': []
  upload: [file: File, request: string]
  download: [file: ProfileFile]
  remove: [file: ProfileFile]
}>()
</script>

<template>
  <UCard :class="portalCardClass({ accent })" :ui="{ body: 'min-w-0 space-y-3 p-5' }">
    <header class="flex items-center justify-between gap-3">
      <div class="flex min-w-0 items-center gap-3">
        <span class="grid size-10 shrink-0 place-items-center rounded-xl bg-tone/15 text-tone">
          <UIcon name="i-lucide-file-text" class="size-5" aria-hidden="true" />
        </span>
        <h2 class="font-display text-lg font-semibold tracking-tight">{{ label }}</h2>
      </div>
      <UButton
        size="md"
        square
        color="neutral"
        variant="ghost"
        class="size-11 rounded-full"
        icon="i-lucide-refresh-cw"
        :aria-label="label + ' aktualisieren'"
        :disabled="refreshDisabled"
        @click="$emit('refresh')"
      />
    </header>
    <ProfileUpload
      :label="label"
      :disabled="uploadDisabled"
      :busy="busy"
      :error="uploadError"
      :notice="uploadNotice"
      @edit="$emit('clear-upload')"
      @submit="(file, request) => $emit('upload', file, request)"
    />
    <ProfileFileList
      :files="files"
      :failed="failed"
      :downloading="downloading"
      :download-error="downloadError"
      :deletable="deletable"
      :deleting="deleting"
      @download="$emit('download', $event)"
      @remove="$emit('remove', $event)"
      @retry="$emit('refresh')"
    />
  </UCard>
</template>
