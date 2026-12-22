<script setup lang="ts">
import Badge from '~/components/ui/Badge.vue'
import { courseStatus, type CourseDetail } from '~/lib/course-library'

defineProps<{ course: CourseDetail }>()
</script>

<template>
  <div class="space-y-5 text-sm wrap-anywhere">
    <div class="flex flex-wrap gap-2 [&>*]:rounded-full [&>*]:px-2.5">
      <Badge>{{ courseStatus(course) }}</Badge>
      <Badge v-if="course.delivery_type" variant="outline">{{
        course.delivery_type === 'online' ? 'Online' : 'Vor Ort'
      }}</Badge>
      <Badge v-if="course.teaching_language" variant="outline">{{
        course.teaching_language.toUpperCase()
      }}</Badge>
      <Badge v-if="course.course_templates?.exam_required" variant="secondary">Mit Prüfung</Badge>
      <Badge v-if="course.own_lecturers_only" variant="secondary">Nur eigene Lehrkräfte</Badge>
      <Badge v-if="course.creation_origin === 'company'" variant="outline">Von der Firma angelegt</Badge>
    </div>
    <p v-if="course.venue && course.delivery_type === 'onsite'">{{ course.venue }}</p>
    <p v-if="course.course_templates?.description" class="leading-relaxed whitespace-pre-line">
      {{ course.course_templates.description }}
    </p>
    <section
      v-if="course.course_templates?.syllabus"
      class="rounded-xl border-l-4 border-l-calendar-mint bg-calendar-mint/10 px-4 py-3"
    >
      <h3 class="mb-1 font-display font-bold tracking-tight">Kursinhalte</h3>
      <p class="whitespace-pre-line">{{ course.course_templates.syllabus }}</p>
    </section>
    <section
      v-if="course.course_templates?.prerequisites"
      class="rounded-xl border-l-4 border-l-calendar-peach bg-calendar-peach/10 px-4 py-3"
    >
      <h3 class="mb-1 font-display font-bold tracking-tight">Voraussetzungen</h3>
      <p class="whitespace-pre-line">{{ course.course_templates.prerequisites }}</p>
    </section>
  </div>
</template>
