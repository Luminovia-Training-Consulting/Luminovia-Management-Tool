<script setup lang="ts">
import ContractUpload from '~/components/molecules/ContractUpload.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import type { ContractFile } from '~/lib/contracts'

defineProps<{
  files: ContractFile[]
  busy: boolean
}>()
const emit = defineEmits<{
  upload: [file: File, request: string]
  downloadFile: [file: ContractFile]
}>()
</script>
<template>
  <Card class="grid min-w-0 gap-3 text-sm">
    <h3 class="font-semibold">Meine Vertragsdateien</h3>
    <ContractUpload :busy="busy" @upload="(file, request) => emit('upload', file, request)" />
    <Button
      v-for="file in files"
      :key="file.id"
      class="justify-start whitespace-normal wrap-anywhere"
      variant="outline"
      :disabled="busy || file.status !== 'clean' || !file.current_version_id"
      @click="emit('downloadFile', file)"
      >{{ file.original_name }}</Button
    >
  </Card>
</template>
