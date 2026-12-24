<script setup lang="ts">
import type { Change, Task } from '~/lib/course-assignments'
import AssignmentAttempt from '~/components/organisms/AssignmentAttempt.vue'

defineProps<{
  attempts: Task['attempts']
  zone: string
  actorId: string
  staffCanManage: boolean
  disabled: boolean
  offset: number
  paginationDisabled: boolean
}>()

defineEmits<{
  change: [item: Change]
  download: [versionId: string | null, fileName: string]
  previous: []
  next: []
}>()
</script>

<template>
  <section class="grid min-w-0 gap-3 border-t pt-3">
    <h4 class="font-semibold">Abgaben</h4>
    <p v-if="!attempts.length" class="text-muted-foreground">Für diese Aufgabe liegen keine Abgaben vor.</p>
    <div v-else class="grid gap-3">
      <AssignmentAttempt
        v-for="attempt in attempts"
        :key="attempt.id"
        :row="attempt"
        :zone="zone"
        :review="staffCanManage && attempt.user_id !== actorId"
        :disabled="disabled"
        @change="$emit('change', $event)"
        @download="$emit('download', attempt.file_version_id, attempt.file_name)"
      />
    </div>
    <div class="flex flex-wrap gap-2">
      <UButton
        v-if="offset > 0"
        color="neutral"
        variant="outline"
        size="sm"
        :disabled="paginationDisabled"
        @click="$emit('previous')"
        >Vorherige</UButton
      >
      <UButton
        v-if="attempts.length === 25"
        color="neutral"
        variant="outline"
        size="sm"
        :disabled="paginationDisabled"
        @click="$emit('next')"
        >Nächste</UButton
      >
    </div>
  </section>
</template>
