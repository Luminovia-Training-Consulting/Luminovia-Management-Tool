<script setup lang="ts">
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import { acceptedFiles } from '~/lib/document-upload'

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
  <UForm
    v-if="canSubmit"
    :state="{}"
    :loading-auto="false"
    class="grid min-w-0 gap-3 border-t pt-3"
    @submit="$emit('submit')"
  >
    <h4 class="font-semibold">Aufgabe abgeben</h4>
    <p class="text-xs text-muted">Maximal 10 MiB. Erlaubte Formate: PDF, Bilder, TXT, Office.</p>
    <PortalFilePicker
      label="Abgabedatei auswählen"
      :accept="acceptedFiles"
      :disabled="disabled"
      @select="$emit('select', $event)"
    />
    <p v-if="submission" class="wrap-anywhere text-xs text-muted">
      {{ submission.file.name }}{{ submission.version ? ' · Hochgeladen' : '' }}
    </p>
    <UButton
      type="submit"
      color="primary"
      variant="solid"
      class="justify-self-start"
      :disabled="disabled || !submission"
    >
      {{ submission?.version ? 'Abgabe erneut einreichen' : 'Hochladen und abgeben' }}
    </UButton>
  </UForm>
  <p v-else-if="showUnavailable" class="text-xs text-muted">
    Diese Aufgabe kann derzeit nicht abgegeben werden.
  </p>
</template>
