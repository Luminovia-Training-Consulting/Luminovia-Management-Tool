<script setup lang="ts">
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import LecturerDirectLinks from '~/components/molecules/LecturerDirectLinks.vue'
import { abortSignalAny } from '~/lib/abort-signal'
import { companyFailure } from '~/lib/company-directory'
import { getNumberFormatter } from '~/lib/format-cache'
import {
  companyLecturers,
  companyFeedback,
  type CompanyLecturers,
  type CompanyFeedback,
  type PeopleContext,
} from '~/lib/people-details'
import { scopedRpc } from '~/lib/scoped-rpc'

const MAX_CACHED_LECTURERS = 100
const MAX_SCORES_PER_LECTURER = 500

const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

const props = defineProps<{ ctx: PeopleContext; search: string }>()
const list = shallowRef<CompanyLecturers>()
const details = shallowRef<CompanyFeedback>()
const ratings = shallowRef<Record<string, { avg: string; count: number }>>({})
const seenScores = new Map<string, Map<string, number>>()
const selected = ref('')
const pages = shallowRef<string[]>([])
const reviews = shallowRef<string[]>([])
const sortBy = ref<'name_asc' | 'name_desc' | 'rating_desc'>('name_asc')
const topicFilter = ref('all')
const lecturerTopics = shallowRef<Record<string, { id: string; label: string }[]>>({})
const failure = ref<'unavailable' | 'denied'>()
const unavailable = ref<'unavailable' | 'denied'>()
const reload = ref(0)
const refresh = ref(0)

const sortItems: Array<{ label: string; value: 'name_asc' | 'name_desc' | 'rating_desc' }> = [
  { label: 'Name (A–Z)', value: 'name_asc' },
  { label: 'Name (Z–A)', value: 'name_desc' },
  { label: 'Beste Bewertung', value: 'rating_desc' },
]

const topicItems = computed(() => {
  const seen = new Map<string, string>()
  for (const entries of Object.values(lecturerTopics.value)) {
    for (const topic of entries) {
      if (!seen.has(topic.id)) seen.set(topic.id, topic.label)
    }
  }
  const sorted = [...seen.entries()]
    .map(([value, label]) => ({ label, value }))
    .sort((a, b) => a.label.localeCompare(b.label, 'de'))
  return [{ label: 'Alle Themen', value: 'all' }, ...sorted]
})

const ratingValues = new Map<string, number>()

const displayedLecturers = computed(() => {
  const items = list.value?.lecturers ?? []
  const filtered =
    topicFilter.value === 'all'
      ? items
      : items.filter((row) => lecturerTopics.value[row.id]?.some((topic) => topic.id === topicFilter.value))
  return [...filtered].sort((a, b) => {
    const nameA = a.display_name || 'Lehrkraft'
    const nameB = b.display_name || 'Lehrkraft'
    if (sortBy.value === 'name_desc') return nameB.localeCompare(nameA, 'de')
    if (sortBy.value === 'rating_desc') {
      const scoreA = ratingValues.get(a.id) ?? -1
      const scoreB = ratingValues.get(b.id) ?? -1
      if (scoreA !== scoreB) return scoreB - scoreA
    }
    return nameA.localeCompare(nameB, 'de')
  })
})

const isModerator = computed(() =>
  props.ctx.roles.some((role) => role === 'admin' || role === 'owner' || role === 'management'),
)
const isAdmin = computed(() => props.ctx.roles.some((role) => role === 'admin' || role === 'owner'))
const moderatingReview = shallowRef<{ id: string; score: number }>()
const moderationHidden = ref(true)
const moderationReason = ref('')
const moderationBusy = ref(false)
const moderationError = ref('')
const moderationNotice = ref('')
const deletingReview = shallowRef<{ id: string; label: string }>()
const avgFormatter = getNumberFormatter('de-DE', {
  minimumFractionDigits: 1,
  maximumFractionDigits: 1,
})

function touchMap<K, V>(map: Map<K, V>, key: K, value: V) {
  if (map.has(key)) map.delete(key)
  map.set(key, value)
}

function updateSummary(lecturerId: string, data: CompanyFeedback) {
  const nextTopics = {
    ...lecturerTopics.value,
    [lecturerId]: data.qualifications.map((topic) => ({
      id: topic.id,
      label: topic.label_de || topic.label_en || 'Thema',
    })),
  }
  let bucket = seenScores.get(lecturerId)
  if (!bucket) {
    bucket = new Map()
  }
  touchMap(seenScores, lecturerId, bucket)
  for (const item of data.reviews) {
    touchMap(bucket, item.id, item.score)
    while (bucket.size > MAX_SCORES_PER_LECTURER) {
      const oldestScoreId = bucket.keys().next().value
      if (oldestScoreId === undefined) break
      bucket.delete(oldestScoreId)
    }
  }
  const nextRatings = { ...ratings.value }
  while (seenScores.size > MAX_CACHED_LECTURERS) {
    const oldestLecturerId = seenScores.keys().next().value
    if (oldestLecturerId === undefined) break
    seenScores.delete(oldestLecturerId)
    ratingValues.delete(oldestLecturerId)
    delete nextRatings[oldestLecturerId]
    delete nextTopics[oldestLecturerId]
  }
  lecturerTopics.value = nextTopics
  if (!bucket.size) {
    ratingValues.delete(lecturerId)
    delete nextRatings[lecturerId]
    ratings.value = nextRatings
    return
  }
  let total = 0
  for (const score of bucket.values()) total += score
  ratingValues.set(lecturerId, total / bucket.size)
  nextRatings[lecturerId] = {
    avg: avgFormatter.format(total / bucket.size),
    count: bucket.size,
  }
  ratings.value = nextRatings
}

function removeScoreEntry(lecturerId: string, reviewId: string) {
  const bucket = seenScores.get(lecturerId)
  if (!bucket || !bucket.delete(reviewId)) return
  if (!bucket.size) {
    seenScores.delete(lecturerId)
    ratingValues.delete(lecturerId)
    const next = { ...ratings.value }
    delete next[lecturerId]
    ratings.value = next
    return
  }
  let total = 0
  for (const score of bucket.values()) total += score
  ratingValues.set(lecturerId, total / bucket.size)
  ratings.value = {
    ...ratings.value,
    [lecturerId]: {
      avg: avgFormatter.format(total / bucket.size),
      count: bucket.size,
    },
  }
}

function openModeration(item: { id: string; score: number }, hidden: boolean) {
  moderationHidden.value = hidden
  moderationReason.value = ''
  moderationError.value = ''
  moderatingReview.value = item
}

function closeModeration() {
  if (moderationBusy.value) return
  moderatingReview.value = undefined
  moderationReason.value = ''
  moderationError.value = ''
}

async function submitModeration() {
  const target = moderatingReview.value
  const reason = moderationReason.value.trim()
  const hidden = moderationHidden.value
  if (!target || moderationBusy.value || !isModerator.value) return
  if (!reason || reason.length > 1000) {
    moderationError.value = 'Bitte eine Begründung angeben (1–1000 Zeichen).'
    return
  }
  moderationBusy.value = true
  moderationError.value = ''
  moderationNotice.value = ''
  try {
    await scopedRpc(props.ctx, 'moderate_course_review', {
      p_review_id: target.id,
      p_hidden: hidden,
      p_reason: reason,
    })
    if (props.ctx.signal.aborted) return
    if (hidden && selected.value) removeScoreEntry(selected.value, target.id)
    moderatingReview.value = undefined
    moderationReason.value = ''
    moderationNotice.value = hidden ? 'Bewertung ausgeblendet.' : 'Bewertung freigegeben.'
    refresh.value++
  } catch (cause) {
    if (!props.ctx.signal.aborted) {
      moderationError.value =
        companyFailure(cause) === 'denied'
          ? hidden
            ? 'Keine Berechtigung zum Ausblenden dieser Bewertung.'
            : 'Keine Berechtigung zum Freigeben dieser Bewertung.'
          : hidden
            ? 'Ausblendung konnte nicht bestätigt werden. Bitte versuche es erneut.'
            : 'Freigabe konnte nicht bestätigt werden. Bitte versuche es erneut.'
    }
  } finally {
    if (!props.ctx.signal.aborted) moderationBusy.value = false
  }
}

function onReviewDeleted() {
  const targetId = deletingReview.value?.id
  if (targetId && selected.value) removeScoreEntry(selected.value, targetId)
  deletingReview.value = undefined
  moderationNotice.value = 'Bewertung endgültig gelöscht.'
  refresh.value++
}

watch(
  () => props.search,
  () => {
    pages.value = []
  },
  { flush: 'sync' },
)
watch(
  [() => props.ctx, () => props.search, () => pages.value.at(-1), reload],
  async (_, __, cleanup) => {
    const ctrl = new AbortController()
    cleanup(() => ctrl.abort())
    const signal = abortSignalAny([props.ctx.signal, ctrl.signal])
    failure.value = undefined
    list.value = undefined
    selected.value = ''
    moderatingReview.value = undefined
    deletingReview.value = undefined
    try {
      const result = await companyLecturers(
        { ...props.ctx, signal },
        props.search,
        pages.value.at(-1) ?? null,
      )
      if (!signal.aborted) list.value = result
    } catch (error) {
      if (!signal.aborted) failure.value = companyFailure(error)
    }
  },
  { immediate: true },
)
watch(
  selected,
  () => {
    reviews.value = []
    moderationNotice.value = ''
    moderatingReview.value = undefined
    deletingReview.value = undefined
  },
  { flush: 'sync' },
)
watch([selected, () => reviews.value.at(-1), refresh], async (_, __, cleanup) => {
  details.value = undefined
  unavailable.value = undefined
  if (!selected.value) return
  const ctrl = new AbortController()
  cleanup(() => ctrl.abort())
  const signal = abortSignalAny([props.ctx.signal, ctrl.signal])
  try {
    const result = await companyFeedback(
      { ...props.ctx, signal },
      selected.value,
      reviews.value.at(-1) ?? null,
    )
    if (!signal.aborted) {
      details.value = result
      updateSummary(selected.value, result)
    }
  } catch (error) {
    if (!signal.aborted) unavailable.value = companyFailure(error)
  }
})
</script>
<template>
  <AsyncState v-if="failure" :state="failure" @retry="reload++" />
  <AsyncState v-else-if="!list" state="loading" />
  <div v-else class="flex min-w-0 items-start gap-4 p-4">
    <div class="grid min-w-0 flex-1 gap-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <p class="text-sm text-muted">
          Aktive Lehrkräfte mit bestätigten Qualifikationen und anonymen Bewertungen
        </p>
        <UButton
          to="/my-reviews"
          size="sm"
          color="primary"
          variant="soft"
          icon="i-lucide-star"
          class="min-h-11 lg:min-h-9 rounded-full"
        >
          Meine Bewertungen
        </UButton>
      </div>
      <div v-if="list.lecturers.length" class="flex flex-wrap items-center gap-2">
        <USelect
          v-model="sortBy"
          :items="sortItems"
          value-key="value"
          label-key="label"
          aria-label="Lehrkräfte sortieren"
          class="min-w-44"
        />
        <USelect
          v-if="topicItems.length > 1"
          v-model="topicFilter"
          :items="topicItems"
          value-key="value"
          label-key="label"
          aria-label="Nach Thema filtern"
          class="min-w-48"
        />
        <UButton
          v-if="topicFilter !== 'all'"
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          class="rounded-full"
          @click="topicFilter = 'all'"
        >
          Filter zurücksetzen
        </UButton>
      </div>
      <AsyncState v-if="!list.lecturers.length || !displayedLecturers.length" state="empty" />
      <ul v-else class="divide-y divide-hairline/80">
        <li
          v-for="row in displayedLecturers"
          :key="row.id"
          class="flex items-center justify-between gap-2 py-1"
        >
          <UButton
            class="min-w-0 flex-1 justify-start rounded-full whitespace-normal text-left wrap-anywhere"
            color="neutral"
            variant="ghost"
            :aria-expanded="selected === row.id"
            @click="selected = row.id"
          >
            {{ row.display_name || 'Lehrkraft' }}
          </UButton>
          <UBadge
            v-if="ratings[row.id]"
            color="neutral"
            variant="soft"
            icon="i-lucide-star"
            class="shrink-0 tabular-nums"
          >
            {{ ratings[row.id]!.avg }} / 5
          </UBadge>
        </li>
      </ul>
      <div v-if="pages.length || list.next" class="flex flex-wrap gap-2">
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="!pages.length"
          @click="pages = pages.slice(0, -1)"
        >
          Zurück
        </UButton>
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="!list.next || pages.includes(list.next)"
          @click="list.next && (pages = [...pages, list.next])"
        >
          Weiter
        </UButton>
      </div>
    </div>
    <UModal
      :open="!!selected"
      :title="list.lecturers.find((row) => row.id === selected)?.display_name || 'Lehrkraft'"
      description="Bewertungen, Unterrichtszeit und Detailinformationen der ausgewählten Lehrkraft."
      :ui="{ content: 'max-h-[92dvh] w-[min(46rem,calc(100%-2rem))] sm:max-w-none' }"
      @update:open="!$event && (selected = '')"
    >
      <template #body>
        <div v-if="selected" class="grid gap-4">
          <div class="flex flex-wrap gap-2 border-b border-hairline/80 pb-3">
            <UBadge
              v-if="ratings[selected]"
              color="neutral"
              variant="soft"
              icon="i-lucide-star"
              class="tabular-nums"
            >
              {{ ratings[selected]!.avg }} / 5 ({{ ratings[selected]!.count }})
            </UBadge>
            <LecturerDirectLinks :lecturer-id="selected" />
          </div>
          <UAlert
            v-if="moderationNotice"
            color="success"
            variant="subtle"
            role="status"
            :description="moderationNotice"
          />
          <AsyncState v-if="unavailable" :state="unavailable" @retry="refresh++" />
          <AsyncState v-else-if="!details" state="loading" />
          <template v-else>
            <p class="text-sm tabular-nums">
              Unterrichtszeit {{ details.lecturer.teaching_minutes.toLocaleString('de') }} Min.
            </p>
            <div v-if="details.qualifications.length" class="flex flex-wrap gap-2">
              <UBadge
                v-for="topic in details.qualifications"
                :key="topic.id"
                color="neutral"
                variant="outline"
                class="whitespace-normal wrap-anywhere"
              >
                {{ topic.label_de || topic.label_en }}
              </UBadge>
            </div>
            <h3 class="font-display font-semibold">Bewertungen</h3>
            <p v-if="!details.reviews.length" class="text-sm text-muted">Keine Bewertungen vorhanden.</p>
            <ul v-else class="divide-y divide-hairline/80">
              <li v-for="item in details.reviews" :key="item.id" class="grid gap-2 py-2 text-sm">
                <div class="flex items-center justify-between gap-2">
                  <span>{{ item.rater_role === 'company' ? 'Unternehmen' : 'Teilnehmende' }}</span>
                  <UBadge color="neutral" variant="outline" class="tabular-nums">{{ item.score }} / 5</UBadge>
                </div>
                <div v-if="isModerator || isAdmin" class="flex flex-wrap gap-2">
                  <UButton
                    v-if="isModerator"
                    size="sm"
                    color="neutral"
                    variant="outline"
                    icon="i-lucide-eye-off"
                    class="min-h-11 lg:min-h-9 rounded-full"
                    @click="openModeration(item, true)"
                  >
                    Ausblenden
                  </UButton>
                  <UButton
                    v-if="isModerator"
                    size="sm"
                    color="neutral"
                    variant="outline"
                    icon="i-lucide-shield-check"
                    class="min-h-11 lg:min-h-9 rounded-full"
                    @click="openModeration(item, false)"
                  >
                    Wiederherstellen / Freigeben
                  </UButton>
                  <UButton
                    v-if="isAdmin"
                    size="sm"
                    color="error"
                    variant="ghost"
                    icon="i-lucide-trash-2"
                    class="min-h-11 lg:min-h-9 rounded-full"
                    @click="
                      deletingReview = {
                        id: item.id,
                        label: `Bewertung (${item.score} / 5)`,
                      }
                    "
                  >
                    Endgültig löschen
                  </UButton>
                </div>
              </li>
            </ul>
            <div v-if="reviews.length || details.next" class="flex flex-wrap gap-2">
              <UButton
                color="neutral"
                variant="outline"
                class="rounded-full"
                :disabled="!reviews.length"
                @click="reviews = reviews.slice(0, -1)"
              >
                Zurück
              </UButton>
              <UButton
                color="neutral"
                variant="outline"
                class="rounded-full"
                :disabled="!details.next || reviews.includes(details.next)"
                @click="details.next && (reviews = [...reviews, details.next])"
              >
                Weiter
              </UButton>
            </div>
          </template>
        </div>
      </template>
    </UModal>
    <UModal
      :open="!!moderatingReview"
      :title="moderationHidden ? 'Bewertung ausblenden' : 'Bewertung wiederherstellen / freigeben'"
      :description="
        moderatingReview
          ? moderationHidden
            ? `Bewertung (${moderatingReview.score} / 5) wird mit Begründung ausgeblendet.`
            : `Bewertung (${moderatingReview.score} / 5) wird mit Begründung freigegeben.`
          : 'Bewertungsstatus mit Begründung aktualisieren.'
      "
      :dismissible="!moderationBusy"
      @update:open="!$event && closeModeration()"
    >
      <template #body>
        <form class="grid gap-3 text-sm" @submit.prevent="submitModeration">
          <div class="grid gap-1.5">
            <label for="review-moderation-reason" class="block text-sm font-medium leading-none"
              >Begründung</label
            >
            <UTextarea
              id="review-moderation-reason"
              v-model="moderationReason"
              :rows="3"
              :maxlength="1000"
              required
              :placeholder="
                moderationHidden
                  ? 'z. B. Verstößt gegen Bewertungsrichtlinien.'
                  : 'z. B. Prüfung abgeschlossen, Bewertung ist zulässig.'
              "
              :disabled="moderationBusy"
              class="w-full"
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
              :disabled="moderationBusy"
              @click="closeModeration"
            >
              Abbrechen
            </UButton>
            <UButton
              type="submit"
              :color="moderationHidden ? 'error' : 'primary'"
              variant="solid"
              class="rounded-full"
              :disabled="moderationBusy || !moderationReason.trim()"
            >
              {{ moderationBusy ? 'Wird gespeichert …' : moderationHidden ? 'Ausblenden' : 'Freigeben' }}
            </UButton>
          </div>
        </form>
      </template>
    </UModal>
    <PermanentDeletionDialog
      v-if="deletingReview"
      :open="!!deletingReview"
      :ctx="ctx"
      kind="course_review"
      :target-id="deletingReview.id"
      :target-label="deletingReview.label"
      @update:open="!$event && (deletingReview = undefined)"
      @deleted="onReviewDeleted"
    />
  </div>
</template>
