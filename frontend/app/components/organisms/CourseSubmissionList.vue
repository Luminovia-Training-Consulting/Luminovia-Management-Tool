<script setup lang="ts">
import type { CourseSubmissionEntry } from '~/lib/course-submissions'
import { courseTime } from '~/lib/course-library'
import { fileSize } from '~/lib/files'
import Button from '~/components/ui/Button.vue'

defineProps<{
  entries: CourseSubmissionEntry[]
  zone: string
  writable: boolean
  disabled?: boolean
  paginationDisabled: boolean
  hasPrevious: boolean
  hasNext: boolean
}>()

defineEmits<{
  download: [entry: CourseSubmissionEntry]
  withdraw: [entry: CourseSubmissionEntry]
  previous: []
  next: []
}>()
</script>

<template>
  <ul v-if="entries.length" class="divide-y border-t">
    <li v-for="entry in entries" :key="entry.version_id" class="grid min-w-0 gap-2 py-3">
      <strong class="wrap-anywhere">{{ entry.name }}</strong>
      <p class="wrap-anywhere text-xs text-muted-foreground">
        {{
          [entry.participant, fileSize(entry.size_bytes), courseTime(entry.submitted_at, zone)]
            .filter(Boolean)
            .join(' · ')
        }}
      </p>
      <div class="flex flex-wrap gap-2">
        <Button variant="outline" size="sm" :disabled="disabled" @click="$emit('download', entry)"
          >Herunterladen</Button
        >
        <Button
          v-if="writable && entry.can_withdraw"
          variant="ghost"
          size="sm"
          :disabled="disabled"
          @click="$emit('withdraw', entry)"
          >Zurückziehen</Button
        >
      </div>
    </li>
  </ul>
  <p v-else class="text-muted-foreground">Noch keine Abgaben vorhanden.</p>

  <div class="flex flex-wrap gap-2">
    <Button
      v-if="hasPrevious"
      variant="outline"
      size="sm"
      :disabled="paginationDisabled"
      @click="$emit('previous')"
      >Vorherige</Button
    >
    <Button v-if="hasNext" variant="outline" size="sm" :disabled="paginationDisabled" @click="$emit('next')"
      >Nächste</Button
    >
  </div>
</template>
