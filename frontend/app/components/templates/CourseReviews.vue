<script setup lang="ts">
import PageHeader from '~/components/atoms/PageHeader.vue'
import CourseRating from '~/components/organisms/CourseRating.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { readReviews, changeReview, type ReviewChange, type OwnReview } from '~/lib/course-learning'
const { value, status, reload, save, busy, notice, warning } = useCourseQuery(() => 'reviews', readReviews)
function review(course: OwnReview, change: ReviewChange) {
  void save(
    async (ctx, rows) => {
      if (!rows.includes(course)) throw new Error('denied')
      await changeReview(ctx, course, change)
    },
    change.kind === 'save' ? 'Bewertung gespeichert.' : 'Bewertung zurückgezogen.',
  )
}
</script>
<template>
  <section class="grid gap-6">
    <PageHeader
      :level="2"
      accent="pink"
      title="Lehrkräfte bewerten"
      description="Rückmeldungen zu abgeschlossenen Kursen abgeben, aktualisieren oder zurückziehen."
    />
    <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
    <AsyncState v-if="!value" :state="status" @retry="reload" />
    <AsyncState v-else-if="!value.length" state="empty" message="Zurzeit kannst du keine Kurse bewerten." />
    <div v-else class="grid gap-4 lg:grid-cols-2">
      <CourseRating
        v-for="row in value"
        :key="row.course_run_id + row.lecturer_id"
        :course="row"
        :disabled="busy || !!warning"
        @change="review(row, $event)"
      />
    </div>
  </section>
</template>
