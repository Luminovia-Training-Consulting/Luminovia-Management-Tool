<script setup lang="ts">
import type { CourseAssignmentTeam } from '../../../shared/courses/course-assignment-schema'
import { courseTime } from '~/lib/course-library'

defineProps<{
  group: CourseAssignmentTeam
  memberNames: string
  zone: string
  disabled: boolean
}>()

defineEmits<{
  edit: [group: CourseAssignmentTeam]
  remove: [group: CourseAssignmentTeam]
}>()
</script>

<template>
  <article class="grid gap-2 rounded-lg border p-3">
    <strong>{{ group.title }}</strong>
    <p class="text-muted-foreground">
      {{ memberNames }}
    </p>
    <p v-if="group.due_at" class="text-xs text-muted-foreground">
      Teamfrist: {{ courseTime(group.due_at, zone) }}
    </p>
    <p v-if="group.max_attempts != null" class="text-xs text-muted-foreground">
      Versuche: {{ group.max_attempts }}
    </p>
    <p v-if="group.rubric" class="text-xs text-muted-foreground">Eigenes Bewertungsraster hinterlegt.</p>
    <p v-if="group.locked" class="text-xs text-muted-foreground">
      Mitglieder sind nach der ersten Abgabe gesperrt. Titel, Frist, Versuche und Bewertungsraster bleiben
      anpassbar.
    </p>
    <div class="flex flex-wrap gap-2">
      <UButton
        type="button"
        size="sm"
        color="neutral"
        variant="outline"
        :disabled="disabled"
        @click="$emit('edit', group)"
        >Bearbeiten</UButton
      >
      <UButton
        v-if="!group.locked"
        type="button"
        size="sm"
        color="neutral"
        variant="ghost"
        :disabled="disabled"
        @click="$emit('remove', group)"
        >Gruppe entfernen</UButton
      >
    </div>
  </article>
</template>
