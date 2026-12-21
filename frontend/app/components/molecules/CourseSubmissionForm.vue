<script setup lang="ts">
import { acceptedFiles } from '~/lib/document-upload'
import Button from '~/components/ui/Button.vue'
import FilePicker from '~/components/ui/FilePicker.vue'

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
  <form class="grid min-w-0 gap-3 border-t pt-3" @submit.prevent="$emit('submit')">
    <h4 class="font-semibold">Datei einreichen</h4>
    <p class="text-xs text-muted-foreground">Maximal 10 MiB. Erlaubte Formate: PDF, Bilder, TXT, Office.</p>
    <FilePicker
      label="Abgabedatei auswählen"
      :accept="acceptedFiles"
      :disabled="disabled"
      @select="$emit('select', $event)"
    />
    <p v-if="upload" class="wrap-anywhere text-xs text-muted-foreground">{{ upload.file.name }}</p>
    <Button type="submit" class="justify-self-start" :disabled="disabled || !upload"
      >Abgabe hochladen</Button
    >
  </form>
</template>
