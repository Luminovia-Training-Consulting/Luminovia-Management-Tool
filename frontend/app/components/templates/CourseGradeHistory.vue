<script setup lang="ts">
import { ref } from 'vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { readHistory, markText } from '~/lib/course-gradebook'
import type { CourseWorkspace } from '~/lib/course-workspace'
import { courseTime } from '~/lib/course-library'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ room: CourseWorkspace; user: string | null }>()
const before = ref<number | null>(null)
const open = ref(false)
const { value, status, reload } = useCourseQuery(
  () => (open.value ? `${props.room.id}:${props.user ?? 'self'}:${String(before.value)}` : ''),
  (ctx) => readHistory(ctx, props.room, props.user, before.value),
  { cacheKey: 'course:grade-history' },
)
function toggle() {
  open.value = !open.value
  if (!open.value) before.value = null
}
</script>
<template>
  <UButton color="neutral" variant="ghost" :aria-expanded="open" @click="toggle">{{
    open ? 'Verlauf schließen' : 'Verlauf anzeigen'
  }}</UButton>
  <template v-if="open">
    <AsyncState v-if="!value" :state="status" @retry="reload" />
    <template v-else
      ><p v-for="mark in value.revisions" :key="mark.revision">
        {{ courseTime(mark.published_at, room.zone ?? null) }} · {{ markText(mark) }} · Version
        {{ mark.revision }} {{ mark.reason }}
      </p>
      <UButton v-if="value.next_before" color="neutral" variant="outline" @click="before = value.next_before"
        >Ältere Versionen</UButton
      >
      <UButton v-if="before" color="neutral" variant="ghost" @click="before = null"
        >Neueste Versionen</UButton
      >
    </template>
  </template>
</template>
