<script setup lang="ts">
import type { CourseAssignmentTeam } from '../../../shared/courses/course-assignment-schema'
import Button from '~/components/ui/Button.vue'
import Dialog from '~/components/ui/Dialog.vue'

defineProps<{
  group: CourseAssignmentTeam | null
  disabled: boolean
}>()

defineEmits<{
  close: []
  confirm: []
}>()
</script>

<template>
  <Dialog
    :open="group !== null"
    title="Gruppe entfernen"
    :description="`Möchtest du die Gruppe „${group?.title ?? ''}“ wirklich entfernen?`"
    class="w-[min(26rem,calc(100%-2rem))]"
    @update:open="
      (open) => {
        if (!open) $emit('close')
      }
    "
  >
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <Button variant="outline" :disabled="disabled" @click="$emit('close')">Abbrechen</Button>
        <Button variant="destructive" :disabled="disabled" @click="$emit('confirm')"
          >Entfernen bestätigen</Button
        >
      </div>
    </template>
  </Dialog>
</template>
