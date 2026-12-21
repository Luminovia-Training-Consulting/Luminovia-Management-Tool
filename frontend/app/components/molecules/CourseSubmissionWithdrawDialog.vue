<script setup lang="ts">
import type { CourseSubmissionEntry } from '~/lib/course-submissions'
import Button from '~/components/ui/Button.vue'
import Dialog from '~/components/ui/Dialog.vue'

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
  <Dialog
    :open="entry !== null"
    title="Abgabe zurückziehen"
    :description="`Möchtest du die Datei „${entry?.name ?? ''}“ wirklich zurückziehen?`"
    class="w-[min(26rem,calc(100%-2rem))] wrap-anywhere"
    @update:open="onOpenChange"
  >
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <Button variant="outline" :disabled="busy" @click="$emit('close')">Abbrechen</Button>
        <Button variant="destructive" :disabled="busy" @click="$emit('confirm')"
          >Zurückziehen bestätigen</Button
        >
      </div>
    </template>
  </Dialog>
</template>
