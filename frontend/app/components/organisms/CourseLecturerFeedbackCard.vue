<script setup lang="ts">
import { MessageSquare, Star } from 'lucide-vue-next'
import { computed } from 'vue'
import { z } from 'zod'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import CourseRating from '~/components/organisms/CourseRating.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { changeReview, readReviews, type OwnReview, type ReviewChange } from '~/lib/course-learning'
import type { CourseDetail } from '~/lib/course-library'
import { courseRpc } from '~/lib/course-request'
import { companyFeedback } from '~/lib/people-details'
import { hasJobStaffRole } from '../../../shared/auth/internal-capabilities'

type FeedbackRow = {
  id: string
  source: string
  score: number
  comment: string
}

type LecturerFeedbackSummary = {
  lecturerId: string
  displayName: string
  average?: string
  count: number
  reviews: FeedbackRow[]
}

type CourseFeedbackData = {
  ownReviews: OwnReview[]
  summaries: LecturerFeedbackSummary[]
}

const lecturerReviewSchema = z.array(
  z.object({
    id: z.uuid(),
    course_run_id: z.uuid().nullable(),
    rating: z.number().int().min(1).max(5),
    comment: z.string().nullable(),
    reviewer_label: z.string().optional(),
  }),
)

const props = defineProps<{ course: CourseDetail }>()
const { roles, loaded: rolesLoaded } = useSessionRoles()

const lecturers = computed(() => {
  const seen = new Map<string, string>()
  for (const job of props.course.jobs) {
    for (const claim of job.job_claims ?? []) {
      const lecturerId = claim.lecturer_id
      if (!lecturerId || seen.has(lecturerId)) continue
      seen.set(lecturerId, claim.profiles?.display_name.trim() || 'Dozent')
    }
  }
  return [...seen.entries()].map(([id, displayName]) => ({ id, displayName }))
})

function formatAverage(scores: number[]) {
  if (!scores.length) return undefined
  const total = scores.reduce((sum, score) => sum + score, 0)
  return (total / scores.length).toLocaleString('de-DE', {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  })
}

const queryKey = computed(() => {
  if (!rolesLoaded.value || !lecturers.value.length) return ''
  return JSON.stringify([props.course.id, lecturers.value.map((item) => item.id), roles.value])
})

const { value, status, reload, save, busy, notice, warning } = useCourseQuery<CourseFeedbackData>(
  () => queryKey.value,
  async (ctx) => {
    const isStaff = hasJobStaffRole(roles.value)
    const isClient = roles.value.includes('client')
    let ownReviews: OwnReview[] = []
    try {
      const all = await readReviews(ctx)
      ownReviews = all.filter((item) => item.course_run_id === props.course.id)
    } catch {
      ownReviews = []
    }
    if (ctx.signal.aborted) return { ownReviews: [], summaries: [] }

    const summaries: LecturerFeedbackSummary[] = []
    for (const lecturer of lecturers.value) {
      if (ctx.signal.aborted) break
      if (isClient && !isStaff) {
        try {
          const result = await companyFeedback(
            { ...ctx, roles: roles.value, permissions: [] },
            lecturer.id,
            null,
          )
          if (result.reviews.length) {
            summaries.push({
              lecturerId: lecturer.id,
              displayName: result.lecturer.display_name || lecturer.displayName,
              average: formatAverage(result.reviews.map((item) => item.score)),
              count: result.reviews.length,
              reviews: result.reviews.map((item) => ({
                id: item.id,
                source: item.rater_role === 'company' ? 'Unternehmen' : 'Teilnehmende',
                score: item.score,
                comment: '',
              })),
            })
          }
        } catch {
          // Best-effort inline feedback; keep course overview usable if denied or unmocked.
        }
        continue
      }
      if (isStaff || isClient) {
        try {
          const raw = await courseRpc(ctx, 'lecturer_reviews', { p_user_id: lecturer.id })
          const parsed = lecturerReviewSchema.safeParse(raw)
          if (parsed.success) {
            const matching = parsed.data.filter((item) => item.course_run_id === props.course.id)
            if (matching.length) {
              summaries.push({
                lecturerId: lecturer.id,
                displayName: lecturer.displayName,
                average: formatAverage(matching.map((item) => item.rating)),
                count: matching.length,
                reviews: matching.map((item) => ({
                  id: item.id,
                  source: item.reviewer_label === 'self' ? 'Eigene Bewertung' : 'Teilnehmende',
                  score: item.rating,
                  comment: item.comment?.trim() ?? '',
                })),
              })
            }
          }
        } catch {
          // Best-effort inline feedback; keep course overview usable if denied or unmocked.
        }
      }
    }
    return { ownReviews, summaries }
  },
)

function submitOwnReview(row: OwnReview, change: ReviewChange) {
  void save(
    async (ctx, data) => {
      if (!data.ownReviews.includes(row)) throw new Error('denied')
      await changeReview(ctx, row, change)
    },
    change.kind === 'save' ? 'Bewertung gespeichert.' : 'Bewertung zurückgezogen.',
  )
}
</script>

<template>
  <Card v-if="lecturers.length" accent="pink" class="grid min-w-0 gap-4 rounded-2xl p-4 text-sm">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="flex items-center gap-2 font-display font-bold tracking-tight">
        <Star class="size-4 text-tone" aria-hidden="true" />
        Dozentenbewertungen
      </h3>
      <Button size="sm" variant="outline" shape="pill" as-child>
        <NuxtLink to="/my-reviews">
          <MessageSquare class="size-4" aria-hidden="true" />
          Alle Bewertungen
        </NuxtLink>
      </Button>
    </div>
    <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
    <AsyncState v-if="!value && status === 'loading'" state="loading" />
    <template v-else-if="value">
      <div v-if="value.summaries.length" class="grid gap-3">
        <section
          v-for="summary in value.summaries"
          :key="summary.lecturerId"
          class="space-y-2 rounded-xl border border-hairline/80 bg-card/80 p-3"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <p class="font-medium wrap-anywhere">{{ summary.displayName }}</p>
            <Badge v-if="summary.average" variant="secondary" class="tabular-nums">
              <Star class="size-3.5" aria-hidden="true" />
              {{ summary.average }} / 5 ({{ summary.count }})
            </Badge>
          </div>
          <ul class="divide-y divide-hairline/70">
            <li v-for="item in summary.reviews" :key="item.id" class="grid gap-1 py-2 first:pt-0 last:pb-0">
              <div class="flex items-center justify-between gap-2">
                <span class="text-xs text-muted-foreground">{{ item.source }}</span>
                <Badge variant="outline" class="tabular-nums">{{ item.score }} / 5</Badge>
              </div>
              <p v-if="item.comment" class="text-xs leading-relaxed whitespace-pre-line wrap-anywhere">
                {{ item.comment }}
              </p>
            </li>
          </ul>
        </section>
      </div>
      <div v-if="value.ownReviews.length" class="grid gap-3">
        <CourseRating
          v-for="row in value.ownReviews"
          :key="row.course_run_id + ':' + row.lecturer_id"
          :course="row"
          :disabled="busy || !!warning"
          @change="submitOwnReview(row, $event)"
        />
      </div>
      <p v-if="!value.summaries.length && !value.ownReviews.length" class="text-xs text-muted-foreground">
        Noch keine Bewertungen für diesen Kurs vorhanden.
      </p>
    </template>
  </Card>
</template>
