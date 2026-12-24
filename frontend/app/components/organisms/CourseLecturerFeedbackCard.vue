<script setup lang="ts">
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import CourseRating from '~/components/organisms/CourseRating.vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { changeReview, readReviews, type OwnReview, type ReviewChange } from '~/lib/course-learning'
import type { CourseDetail } from '~/lib/course-library'
import { courseRpc } from '~/lib/course-request'
import { getNumberFormatter } from '~/lib/format-cache'
import { companyFeedback } from '~/lib/people-details'
import type { TemplateContext } from '~/lib/template-library'
import { portalCardClass } from '~/lib/tones'
import { hasJobStaffRole } from '../../../shared/auth/internal-capabilities'

const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

type FeedbackRow = {
  id: string
  source: string
  score: number
  comment: string
  hidden?: boolean
  moderationReason?: string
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
    hidden: z.boolean().optional(),
    moderation_reason: z.string().optional(),
  }),
)

const props = defineProps<{ course: CourseDetail }>()
const { roles, loaded: rolesLoaded, error: rolesError, retry: retryRoles } = useSessionRoles()
const activeCtx = shallowRef<TemplateContext>()
const isModerator = computed(() =>
  roles.value.some((role) => role === 'admin' || role === 'owner' || role === 'management'),
)
const isAdmin = computed(() => roles.value.some((role) => role === 'admin' || role === 'owner'))
const moderatingReview = shallowRef<FeedbackRow>()
const moderationReason = ref('')
const moderationError = ref('')
const deletingReview = shallowRef<{ id: string; label: string }>()
const avgFormatter = getNumberFormatter('de-DE', {
  minimumFractionDigits: 1,
  maximumFractionDigits: 1,
})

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
  return avgFormatter.format(total / scores.length)
}

const queryKey = computed(() => {
  if (!rolesLoaded.value || rolesError.value || !lecturers.value.length) return ''
  return JSON.stringify([props.course.id, lecturers.value.map((item) => item.id), roles.value])
})

watch(queryKey, () => {
  activeCtx.value = undefined
  moderatingReview.value = undefined
  moderationReason.value = ''
  moderationError.value = ''
  deletingReview.value = undefined
})

const { value, status, reload, save, busy, notice, warning } = useCourseQuery<CourseFeedbackData>(
  () => queryKey.value,
  async (ctx) => {
    activeCtx.value = ctx
    const isStaff = hasJobStaffRole(roles.value)
    const isClient = roles.value.includes('client')
    const ownTask = readReviews(ctx).then((all) =>
      all.filter((item) => item.course_run_id === props.course.id),
    )
    const summaryTasks = lecturers.value.map(async (lecturer): Promise<LecturerFeedbackSummary | null> => {
      if (isClient && !isStaff) {
        const result = await companyFeedback(
          { ...ctx, roles: roles.value, permissions: [] },
          lecturer.id,
          null,
        )
        if (!result.reviews.length) return null
        return {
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
        }
      }
      if (isStaff || isClient) {
        const raw = await courseRpc(ctx, 'lecturer_reviews', { p_user_id: lecturer.id })
        const parsed = lecturerReviewSchema.safeParse(raw)
        if (!parsed.success) return null
        const matching = parsed.data.filter((item) => item.course_run_id === props.course.id)
        if (!matching.length) return null
        return {
          lecturerId: lecturer.id,
          displayName: lecturer.displayName,
          average: formatAverage(matching.map((item) => item.rating)),
          count: matching.length,
          reviews: matching.map((item) => ({
            id: item.id,
            source: item.reviewer_label === 'self' ? 'Eigene Bewertung' : 'Teilnehmende',
            score: item.rating,
            comment: item.comment?.trim() ?? '',
            hidden: item.hidden,
            moderationReason: item.moderation_reason?.trim() || '',
          })),
        }
      }
      return null
    })
    const [ownResult, ...summaryResults] = await Promise.allSettled([ownTask, ...summaryTasks])
    if (ctx.signal.aborted) return { ownReviews: [], summaries: [] }
    const ownReviews = ownResult.status === 'fulfilled' ? ownResult.value : []
    const summaries: LecturerFeedbackSummary[] = []
    for (const res of summaryResults) {
      if (res.status === 'fulfilled' && res.value) summaries.push(res.value)
    }
    return { ownReviews, summaries }
  },
  { cacheKey: 'course:lecturer-feedback' },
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

function openModeration(item: FeedbackRow) {
  moderationReason.value = item.moderationReason ?? ''
  moderationError.value = ''
  moderatingReview.value = item
}

function closeModeration() {
  if (busy.value) return
  moderatingReview.value = undefined
  moderationReason.value = ''
  moderationError.value = ''
}

function submitModeration() {
  const target = moderatingReview.value
  const reason = moderationReason.value.trim()
  if (!target || busy.value || !isModerator.value) return
  if (!reason || reason.length > 1000) {
    moderationError.value = 'Bitte eine Begründung angeben (1–1000 Zeichen).'
    return
  }
  moderationError.value = ''
  void save(async (ctx) => {
    await courseRpc(ctx, 'moderate_course_review', {
      p_review_id: target.id,
      p_hidden: false,
      p_reason: reason,
    })
    moderatingReview.value = undefined
    moderationReason.value = ''
  }, 'Bewertung freigegeben.')
}

function onReviewDeleted() {
  deletingReview.value = undefined
  reload()
}
</script>

<template>
  <UCard
    v-if="lecturers.length"
    :class="portalCardClass({ accent: 'pink' })"
    :ui="{ body: 'grid min-w-0 gap-4 p-4 text-sm' }"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="flex items-center gap-2 font-display font-bold tracking-tight">
        <UIcon name="i-lucide-star" class="size-4 text-tone" aria-hidden="true" />
        Dozentenbewertungen
      </h3>
      <UButton
        to="/my-reviews"
        size="sm"
        color="neutral"
        variant="outline"
        icon="i-lucide-message-square"
        class="rounded-full"
      >
        Alle Bewertungen
      </UButton>
    </div>
    <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
    <AsyncState
      v-if="rolesError"
      :state="rolesError"
      message="Rolleninformationen konnten nicht geladen werden."
      @retry="retryRoles"
    />
    <AsyncState
      v-else-if="!rolesLoaded || (!value && status === 'loading')"
      state="loading"
      variant="cards"
      :count="1"
    />
    <template v-else-if="value">
      <div v-if="value.summaries.length" class="grid gap-3">
        <section
          v-for="summary in value.summaries"
          :key="summary.lecturerId"
          class="space-y-2 rounded-xl border border-hairline/80 bg-card/80 p-3"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <p class="font-medium wrap-anywhere">{{ summary.displayName }}</p>
            <UBadge v-if="summary.average" color="neutral" variant="subtle" class="tabular-nums">
              <UIcon name="i-lucide-star" class="size-3.5" aria-hidden="true" />
              {{ summary.average }} / 5 ({{ summary.count }})
            </UBadge>
          </div>
          <ul class="divide-y divide-hairline/70">
            <li v-for="item in summary.reviews" :key="item.id" class="grid gap-1.5 py-2 first:pt-0 last:pb-0">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex flex-wrap items-center gap-2">
                  <span class="text-xs text-muted-foreground">{{ item.source }}</span>
                  <UBadge v-if="item.hidden" color="warning" variant="subtle">Ausgeblendet</UBadge>
                </div>
                <UBadge color="neutral" variant="outline" class="tabular-nums">{{ item.score }} / 5</UBadge>
              </div>
              <p v-if="item.comment" class="text-xs leading-relaxed whitespace-pre-line wrap-anywhere">
                {{ item.comment }}
              </p>
              <div v-if="(isModerator && item.hidden) || isAdmin" class="flex flex-wrap gap-2 pt-1">
                <UButton
                  v-if="isModerator && item.hidden"
                  size="sm"
                  color="neutral"
                  variant="outline"
                  icon="i-lucide-shield-check"
                  class="rounded-full"
                  :disabled="busy"
                  @click="openModeration(item)"
                >
                  Wiederherstellen / Freigeben
                </UButton>
                <UButton
                  v-if="isAdmin && activeCtx"
                  size="sm"
                  color="error"
                  variant="ghost"
                  icon="i-lucide-trash-2"
                  class="rounded-full"
                  :disabled="busy"
                  @click="
                    deletingReview = {
                      id: item.id,
                      label: `Bewertung von ${summary.displayName} (${item.score} / 5)`,
                    }
                  "
                >
                  Endgültig löschen
                </UButton>
              </div>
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
    <UModal
      v-if="moderatingReview"
      :open="!!moderatingReview"
      title="Bewertung wiederherstellen / freigeben"
      :description="`Bewertung (${moderatingReview.score} / 5) wird mit Begründung freigegeben.`"
      @update:open="!$event && closeModeration()"
    >
      <template #body>
        <form class="grid gap-3 text-sm" @submit.prevent="submitModeration">
          <div class="grid gap-1.5">
            <label for="course-review-moderation-reason" class="text-sm font-medium leading-none">
              Begründung
            </label>
            <UTextarea
              id="course-review-moderation-reason"
              v-model="moderationReason"
              :rows="3"
              :maxlength="1000"
              required
              class="w-full"
              placeholder="z. B. Prüfung abgeschlossen, Bewertung ist zulässig."
              :disabled="busy"
            />
          </div>
          <UAlert
            v-if="moderationError"
            color="error"
            variant="subtle"
            role="alert"
            :description="moderationError"
          />
          <div class="flex flex-wrap justify-end gap-2">
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="busy"
              @click="closeModeration"
            >
              Abbrechen
            </UButton>
            <UButton
              type="submit"
              color="primary"
              variant="solid"
              class="rounded-full"
              :disabled="busy || !moderationReason.trim()"
            >
              {{ busy ? 'Wird gespeichert …' : 'Freigeben' }}
            </UButton>
          </div>
        </form>
      </template>
    </UModal>
    <PermanentDeletionDialog
      v-if="deletingReview && activeCtx"
      :open="!!deletingReview"
      :ctx="activeCtx"
      kind="course_review"
      :target-id="deletingReview.id"
      :target-label="deletingReview.label"
      @update:open="!$event && (deletingReview = undefined)"
      @deleted="onReviewDeleted"
    />
  </UCard>
</template>
