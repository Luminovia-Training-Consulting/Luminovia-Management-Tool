<script setup lang="ts">
import type { Task } from '~/lib/course-assignments'
import { courseTime } from '~/lib/course-library'

defineProps<{
  detail: Task
  zone: string
}>()
</script>

<template>
  <div class="grid gap-1 border-t pt-3 wrap-anywhere">
    <h4 class="text-base font-semibold">{{ detail.title }}</h4>
    <p class="whitespace-pre-wrap">{{ detail.instructions }}</p>
    <p class="text-xs text-muted-foreground">
      Abgabefrist ({{ zone }}): {{ courseTime(detail.effective_due_at, zone) }}
    </p>
    <p v-if="detail.published_version" class="text-xs text-muted-foreground">
      Version {{ detail.published_version }} veröffentlicht
    </p>
  </div>
</template>
