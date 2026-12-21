<script setup lang="ts">
import { RefreshCw } from 'lucide-vue-next'
import ProfileFileList from '~/components/molecules/ProfileFileList.vue'
import ProfileUpload from '~/components/molecules/ProfileUpload.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import type { ProfileFile } from '~/lib/profile'

defineProps<{
  label: string
  files?: ProfileFile[]
  failed: boolean
  refreshDisabled: boolean
  uploadDisabled: boolean
  busy: boolean
  uploadError: string
  uploadNotice: string
  downloading: string
  downloadError: string
}>()

defineEmits<{
  refresh: []
  'clear-upload': []
  upload: [file: File, request: string]
  download: [file: ProfileFile]
}>()
</script>

<template>
  <Card class="min-w-0 space-y-3">
    <header class="flex items-center justify-between gap-3">
      <h2 class="font-semibold">{{ label }}</h2>
      <Button
        size="icon"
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
      @download="$emit('download', $event)"
      @retry="$emit('refresh')"
    />
  </Card>
</template>
