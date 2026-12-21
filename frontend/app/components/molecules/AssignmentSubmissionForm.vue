<script setup lang="ts">
import { acceptedFiles } from '~/lib/document-upload'
import Button from '~/components/ui/Button.vue'
import FilePicker from '~/components/ui/FilePicker.vue'

defineProps<{
  canSubmit: boolean
  showUnavailable: boolean
  submission?: { file: File; key: string; version?: string }
  disabled: boolean
}>()

defineEmits<{
  select: [file: File]
  submit: []
}>()
</script>

<template>
  <form v-if="canSubmit" class="grid min-w-0 gap-3 border-t pt-3" @submit.prevent="$emit('submit')">
    <h4 class="font-semibold">Aufgabe abgeben</h4>
    <p class="text-xs text-muted-foreground">Maximal 10 MiB. Erlaubte Formate: PDF, Bilder, TXT, Office.</p>
    <FilePicker
      label="Abgabedatei auswählen"
      :accept="acceptedFiles"
      :disabled="disabled"
      @select="$emit('select', $event)"
    />
    <p v-if="submission" class="wrap-anywhere text-xs text-muted-foreground">
      {{ submission.file.name }}{{ submission.version ? ' · Hochgeladen' : '' }}
    </p>
    <Button type="submit" class="justify-self-start" :disabled="disabled || !submission">
      {{ submission?.version ? 'Abgabe erneut einreichen' : 'Hochladen und abgeben' }}
    </Button>
  </form>
  <p v-else-if="showUnavailable" class="text-xs text-muted-foreground">
    Diese Aufgabe kann derzeit nicht abgegeben werden.
  </p>
</template>
