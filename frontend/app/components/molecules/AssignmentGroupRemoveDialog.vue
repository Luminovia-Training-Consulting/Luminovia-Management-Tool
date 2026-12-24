<script setup lang="ts">
import type { CourseAssignmentTeam } from '../../../shared/courses/course-assignment-schema'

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
  <UModal
    :open="group !== null"
    title="Gruppe entfernen"
    :description="`Möchtest du die Gruppe „${group?.title ?? ''}“ wirklich entfernen?`"
    :ui="{ content: 'w-[min(26rem,calc(100%-2rem))]' }"
    @update:open="
      (open) => {
        if (!open) $emit('close')
      }
    "
  >
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <UButton type="button" color="neutral" variant="outline" :disabled="disabled" @click="$emit('close')"
          >Abbrechen</UButton
        >
        <UButton type="button" color="error" variant="solid" :disabled="disabled" @click="$emit('confirm')"
          >Entfernen bestätigen</UButton
        >
      </div>
    </template>
  </UModal>
</template>
