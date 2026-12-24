<script setup lang="ts">
import CourseSessionFields from '~/components/molecules/CourseSessionFields.vue'
import type { SlotDraft } from '~/lib/course-planning'

const props = defineProps<{
  slots: SlotDraft[]
  timeZone: string
  canEditRunOverrides: boolean
  canEditLinkedSchedule: boolean
  saving: boolean
}>()

const emit = defineEmits<{
  'update:slots': [value: SlotDraft[]]
  saveRun: []
  editLinkedSchedule: []
}>()
</script>

<template>
  <div class="grid gap-4">
    <template v-if="!props.canEditRunOverrides">
      <UAlert
        color="warning"
        variant="subtle"
        description="Verknüpfte Termine werden über die Auftragsprüfung synchronisiert, damit Buchungen und Fristen konsistent bleiben."
      />
      <UButton
        v-if="props.canEditLinkedSchedule"
        type="button"
        color="neutral"
        variant="outline"
        class="justify-self-start"
        label="Verknüpfte Kurstermine prüfen & ändern"
        @click="emit('editLinkedSchedule')"
      />
    </template>
    <template v-else>
      <CourseSessionFields
        :model-value="props.slots"
        :time-zone="props.timeZone"
        :disabled="props.saving"
        @update:model-value="emit('update:slots', $event)"
      />
      <div class="flex justify-end">
        <UButton type="button" :disabled="props.saving" label="Termine speichern" @click="emit('saveRun')" />
      </div>
    </template>
  </div>
</template>
