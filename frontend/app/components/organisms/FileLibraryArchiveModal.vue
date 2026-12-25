<script setup lang="ts">
import type { LibraryFile } from '~/lib/files'

defineProps<{
  targets: readonly LibraryFile[]
  skippedCount: number
  batchActive: boolean
}>()

const emit = defineEmits<{
  close: []
  confirm: []
}>()
</script>

<template>
  <UModal
    :open="targets.length > 0"
    title="Dateien archivieren?"
    :description="
      (targets.length === 1
        ? `„${targets[0]!.original_name}“ wird für alle Zugriffsberechtigten archiviert.`
        : targets.length + ' Datei(en) werden für alle Zugriffsberechtigten archiviert.') +
      (skippedCount ? ' ' + skippedCount + ' ohne Archivrecht werden übersprungen.' : '')
    "
    :dismissible="!batchActive"
    @update:open="(value: boolean) => !value && emit('close')"
  >
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton color="neutral" variant="outline" :disabled="batchActive" @click="emit('close')"
          >Abbrechen</UButton
        >
        <UButton
          color="error"
          variant="solid"
          :disabled="batchActive || !targets.length"
          @click="emit('confirm')"
        >
          Archivierung bestätigen
        </UButton>
      </div>
    </template>
  </UModal>
</template>
