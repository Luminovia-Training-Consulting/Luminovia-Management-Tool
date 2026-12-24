<script setup lang="ts">
import { FileText, RefreshCw } from 'lucide-vue-next'
import ProfileFileList from '~/components/molecules/ProfileFileList.vue'
import ProfileUpload from '~/components/molecules/ProfileUpload.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import type { ProfileFile } from '~/lib/profile'
import type { Tone } from '~/lib/tones'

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
  <Card :accent="accent" class="min-w-0 space-y-3 rounded-2xl">
    <header class="flex items-center justify-between gap-3">
      <div class="flex min-w-0 items-center gap-3">
        <span class="grid size-10 shrink-0 place-items-center rounded-xl bg-tone/15 text-tone">
          <FileText class="size-5" aria-hidden="true" />
        </span>
        <h2 class="font-display text-lg font-semibold tracking-tight">{{ label }}</h2>
      </div>
      <Button
        size="icon"
        shape="pill"
        variant="ghost"
        :aria-label="label + ' aktualisieren'"
        :disabled="refreshDisabled"
        @click="$emit('refresh')"
      >
        <RefreshCw aria-hidden="true" />
      </Button>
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
  </Card>
</template>
