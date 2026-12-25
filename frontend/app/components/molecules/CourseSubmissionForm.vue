<script setup lang="ts">
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import { acceptedFiles } from '~/lib/document-upload'

defineProps<{
  upload?: { file: File; key: string }
  disabled?: boolean
}>()

defineEmits<{
  select: [file: File]
  submit: []
}>()
</script>

<template>
  <UForm :state="{}" :loading-auto="false" class="grid min-w-0 gap-3 border-t pt-3" @submit="$emit('submit')">
    <h4 class="font-semibold">Datei einreichen</h4>
    <p class="text-xs text-muted">Maximal 10 MiB. Erlaubte Formate: PDF, Bilder, TXT, Office.</p>
    <PortalFilePicker
      label="Abgabedatei auswählen"
      :accept="acceptedFiles"
      :disabled="disabled"
      @select="$emit('select', $event)"
    />
    <p v-if="upload" class="wrap-anywhere text-xs text-muted">{{ upload.file.name }}</p>
    <UButton
      type="submit"
      color="primary"
      variant="solid"
      class="justify-self-start"
      :disabled="disabled || !upload"
      >Abgabe hochladen</UButton
    >
  </UForm>
</template>
