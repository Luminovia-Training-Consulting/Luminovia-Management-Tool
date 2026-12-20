<script setup lang="ts">
import CourseOrderRow from '~/components/molecules/CourseOrderRow.vue'
import Badge from '~/components/ui/Badge.vue'
import { courseStatus, courseTime, type CourseDetail, type PriceView } from '~/lib/course-library'

defineProps<{ course: CourseDetail; showPrices: boolean; price?: PriceView }>()
defineEmits<{ priceRequest: [id: string] }>()
</script>

<template>
  <div class="space-y-5 text-sm wrap-anywhere">
    <div class="flex flex-wrap gap-2">
      <Badge>{{ courseStatus(course) }}</Badge>
      <Badge v-if="course.delivery_type" variant="outline">{{
        course.delivery_type === 'online' ? 'Online' : 'Vor Ort'
      }}</Badge>
      <Badge v-if="course.teaching_language" variant="outline">{{
        course.teaching_language.toUpperCase()
      }}</Badge>
      <Badge v-if="course.course_templates?.exam_required" variant="secondary">Mit Prüfung</Badge>
    </div>
    <p v-if="course.venue && course.delivery_type === 'onsite'">{{ course.venue }}</p>
    <p v-if="course.course_templates?.description" class="whitespace-pre-line">
      {{ course.course_templates.description }}
    </p>
    <section v-if="course.jobs.length" class="space-y-2">
      <h3 class="font-semibold">Aufträge</h3>
      <ul class="space-y-2">
        <CourseOrderRow
          v-for="job in course.jobs"
          :key="job.id"
          :order="job"
          :show-prices="showPrices"
          :price="price?.job === job.id ? price : undefined"
          @price-request="$emit('priceRequest', $event)"
        />
      </ul>
    </section>
    <section class="space-y-2">
      <h3 class="font-semibold">Termine ({{ course.course_sessions.length }})</h3>
      <p v-if="!course.course_sessions.length" class="text-muted-foreground">Noch keine Termine geplant.</p>
      <template v-else>
        <p class="text-xs text-muted-foreground">{{ course.time_zone || 'UTC' }}</p>
        <ol class="max-h-72 divide-y overflow-y-auto tabular-nums">
          <li v-for="slot in course.course_sessions" :key="slot.id" class="py-2">
            <time :datetime="slot.starts_at">{{ courseTime(slot.starts_at, course.time_zone) }}</time>
            <span class="block text-xs text-muted-foreground"
              >bis {{ courseTime(slot.ends_at, course.time_zone) }}</span
            >
          </li>
        </ol>
      </template>
    </section>
    <section v-if="course.course_templates?.syllabus">
      <h3 class="mb-1 font-semibold">Kursinhalte</h3>
      <p class="whitespace-pre-line">{{ course.course_templates.syllabus }}</p>
    </section>
    <section v-if="course.course_templates?.prerequisites">
      <h3 class="mb-1 font-semibold">Voraussetzungen</h3>
      <p class="whitespace-pre-line">{{ course.course_templates.prerequisites }}</p>
    </section>
  </div>
</template>
