<script setup lang="ts">
import type { CourseSubmissionEntry } from '~/lib/course-submissions'

const props = defineProps<{
  entry: CourseSubmissionEntry | null
  busy: boolean
}>()

const emit = defineEmits<{
  close: []
  confirm: []
}>()

function onOpenChange(open: boolean) {
  if (!open && !props.busy) emit('close')
}
</script>

<template>
  <UModal
    :open="entry !== null"
    title="Abgabe zurückziehen"
    :description="`Möchtest du die Datei „${entry?.name ?? ''}“ wirklich zurückziehen?`"
    :dismissible="!busy"
    :close="!busy"
    :ui="{ content: 'w-[min(26rem,calc(100%-2rem))] wrap-anywhere' }"
    @update:open="onOpenChange"
  >
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton color="neutral" variant="outline" :disabled="busy" @click="$emit('close')"
          >Abbrechen</UButton
        >
        <UButton color="error" variant="solid" :disabled="busy" @click="$emit('confirm')"
          >Zurückziehen bestätigen</UButton
        >
      </div>
    </template>
  </UModal>
</template>
