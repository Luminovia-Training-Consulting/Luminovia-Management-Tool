<script setup lang="ts">
import type { TabsItem } from '@nuxt/ui'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import ExportButton from '~/components/atoms/ExportButton.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import CourseRating from '~/components/organisms/CourseRating.vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { readReviews, changeReview, type ReviewChange, type OwnReview } from '~/lib/course-learning'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { deCollator, formatDateDe } from '~/lib/format-cache'
import { scopedRpc } from '~/lib/scoped-rpc'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

type ReviewFilter = 'all' | 'open' | 'rated' | 'hidden'
type ReviewSort = 'date_desc' | 'date_asc' | 'title_asc' | 'rating_desc'

const sortItems: PortalSelectItem[] = [
  selectItem('Kursende: Neueste zuerst', 'date_desc'),
  selectItem('Kursende: Älteste zuerst', 'date_asc'),
  selectItem('Titel: A–Z', 'title_asc'),
  selectItem('Bewertung: Höchste zuerst', 'rating_desc'),
]

const receivedReviewSchema = z.object({
  id: z.string(),
  course_run_id: z.string().nullable(),
  course_title: z.string().nullable(),
  rating: z.number().int().min(1).max(5),
  comment: z.string().nullable(),
  version: z.number().int(),
  created_at: z.string().nullable(),
  updated_at: z.string().nullable(),
  mine: z.boolean(),
  reviewer_label: z.string(),
  reviewer_id: z.string().nullable(),
  hidden: z.boolean(),
  moderation_reason: z.string().nullable(),
})
type ReceivedReview = z.infer<typeof receivedReviewSchema>

const client = usePortal()
const { session, permissions } = usePortalAuth()
const { roles } = useSessionRoles()
const hasLecturerRole = computed(() =>
  roles.value.some((role) => role === 'lecturer' || role === 'senior_lecturer'),
)

const activeTab = ref('given')
const tabItems = computed<TabsItem[]>(() => [
  { value: 'given', label: 'Abgegebene Bewertungen', slot: 'given' },
  ...(hasLecturerRole.value ? [{ value: 'received', label: 'Erhaltene Bewertungen', slot: 'received' }] : []),
])
watch(tabItems, (items) => {
  if (!items.some((item) => item.value === activeTab.value)) activeTab.value = 'given'
})

const received = shallowRef<ReceivedReview[]>()
const receivedLoading = ref(false)
const receivedError = ref<'denied' | 'unavailable'>()
let receivedController: AbortController | undefined

async function loadReceived() {
  const actor = session.value
  if (!client || !actor || !hasLecturerRole.value) return
  receivedController?.abort()
  const ctrl = new AbortController()
  receivedController = ctrl
  receivedLoading.value = true
  receivedError.value = undefined
  try {
    const raw = await scopedRpc(
      { client, session: actor, permissions: permissions.value, signal: ctrl.signal },
      'lecturer_reviews',
      { p_user_id: actor.user.id },
    )
    if (ctrl.signal.aborted) return
    received.value = receivedReviewSchema.array().parse(raw)
  } catch (cause) {
    if (!ctrl.signal.aborted) {
      const code = cause && typeof cause === 'object' && 'code' in cause ? String(cause.code) : ''
      receivedError.value = code === '42501' ? 'denied' : 'unavailable'
    }
  } finally {
    if (receivedController === ctrl) receivedController = undefined
    if (!ctrl.signal.aborted) receivedLoading.value = false
  }
}

watch(
  [activeTab, hasLecturerRole, () => session.value?.user.id ?? ''],
  ([tab, isLecturer, userId], prev) => {
    if (prev && prev[2] !== userId) {
      receivedController?.abort()
      received.value = undefined
      receivedError.value = undefined
    }
    if (
      tab === 'received' &&
      isLecturer &&
      userId &&
      received.value === undefined &&
      !receivedLoading.value
    ) {
      void loadReceived()
    }
  },
  { immediate: true },
)
onScopeDispose(() => receivedController?.abort())

const receivedKpis = computed(() => {
  const rows = received.value ?? []
  const count = rows.length
  const sum = rows.reduce((total, row) => total + row.rating, 0)
  const average = count > 0 ? (sum / count).toFixed(1).replace('.', ',') : null
  const buckets = [5, 4, 3, 2, 1].map((stars) => ({
    stars,
    count: rows.filter((row) => row.rating === stars).length,
  }))
  return { count, average, buckets }
})

const { value, status, reload, save, busy, notice, warning } = useCourseQuery(() => 'reviews', readReviews, {
  cacheKey: 'course:reviews',
})
const search = ref('')
const statusFilter = ref<ReviewFilter>('all')
const sort = ref<ReviewSort>('date_desc')

function onSortChange(next: unknown) {
  const normalized = fromSelectValue(next)
  if (
    normalized === 'date_desc' ||
    normalized === 'date_asc' ||
    normalized === 'title_asc' ||
    normalized === 'rating_desc'
  ) {
    sort.value = normalized
  }
}

const filterPills: { value: ReviewFilter; label: string }[] = [
  { value: 'all', label: 'Alle' },
  { value: 'open', label: 'Offen' },
  { value: 'rated', label: 'Bewertet' },
  { value: 'hidden', label: 'Ausgeblendet' },
]

function activeReview(row: OwnReview) {
  return row.review && !row.review.deleted ? row.review : null
}

function rowKey(row: OwnReview) {
  return `${row.course_run_id}:${row.lecturer_id}:${row.review?.id ?? 'none'}:${row.review?.version ?? 0}:${row.review?.deleted ? 1 : 0}`
}

const kpis = computed(() => {
  const rows = value.value ?? []
  let rated = 0
  let open = 0
  let hidden = 0
  let sum = 0
  for (const row of rows) {
    const rev = activeReview(row)
    if (!rev) open++
    else {
      rated++
      sum += rev.rating
      if (rev.hidden) hidden++
    }
  }
  const average = rated > 0 ? (sum / rated).toFixed(1).replace('.', ',') : null
  return { total: rows.length, rated, open, hidden, average }
})

const filteredRows = computed(() => {
  const term = search.value.trim().toLocaleLowerCase('de')
  const matched = (value.value ?? []).filter((row) => {
    const rev = activeReview(row)
    if (statusFilter.value === 'open' && rev) return false
    if (statusFilter.value === 'rated' && !rev) return false
    if (statusFilter.value === 'hidden' && !rev?.hidden) return false
    if (!term) return true
    return [row.title, row.lecturer_name, rev?.comment ?? ''].join(' ').toLocaleLowerCase('de').includes(term)
  })
  switch (sort.value) {
    case 'date_asc':
      return matched.sort((a, b) => a.ends_at.localeCompare(b.ends_at))
    case 'title_asc':
      return matched.sort((a, b) => deCollator.compare(a.title, b.title))
    case 'rating_desc':
      return matched.sort((a, b) => (activeReview(b)?.rating ?? 0) - (activeReview(a)?.rating ?? 0))
    default:
      return matched.sort((a, b) => b.ends_at.localeCompare(a.ends_at))
  }
})

function exportCsv() {
  if (!filteredRows.value.length) return
  downloadCsv(
    'luminovia-bewertungen.csv',
    ['Kurs', 'Lehrkraft', 'Ende', 'Status', 'Bewertung', 'Kommentar'],
    filteredRows.value.map((row) => {
      const rev = activeReview(row)
      return [
        row.title,
        row.lecturer_name,
        row.ends_at,
        !rev ? 'Offen' : rev.hidden ? 'Ausgeblendet' : 'Bewertet',
        rev?.rating ?? '',
        rev?.comment ?? '',
      ]
    }),
  )
}

function exportJson() {
  if (!filteredRows.value.length) return
  saveBlob(
    new Blob([JSON.stringify(filteredRows.value, null, 2)], { type: 'application/json;charset=utf-8' }),
    'luminovia-bewertungen.json',
  )
}

const hasActiveFilters = computed(
  () => Boolean(search.value.trim()) || statusFilter.value !== 'all' || sort.value !== 'date_desc',
)

function resetFilters() {
  search.value = ''
  statusFilter.value = 'all'
  sort.value = 'date_desc'
}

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
      :title="hasLecturerRole ? 'Bewertungen' : 'Lehrkräfte bewerten'"
      :description="
        hasLecturerRole
          ? 'Abgegebene Rückmeldungen verwalten und erhaltene Kursbewertungen einsehen.'
          : 'Rückmeldungen zu abgeschlossenen Kursen abgeben, aktualisieren oder zurückziehen.'
      "
    />
    <UTabs
      v-if="hasLecturerRole"
      v-model="activeTab"
      :items="tabItems"
      aria-label="Bewertungsbereiche"
      :ui="{ content: 'grid gap-6 pt-2' }"
    >
      <template #given>
        <div class="grid gap-6">
          <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
          <AsyncState v-if="!value" :state="status" variant="cards" @retry="reload" />
          <AsyncState
            v-else-if="!value.length"
            state="empty"
            message="Zurzeit kannst du keine Kurse bewerten."
          />
          <template v-else>
            <UCard :class="portalCardClass({ accent: 'pink' })" :ui="{ body: 'grid gap-3 p-4' }">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex flex-wrap items-center gap-1.5 text-xs tabular-nums">
                  <UBadge color="neutral" variant="outline">Gesamt: {{ kpis.total }}</UBadge>
                  <UBadge color="warning" variant="subtle">Offen: {{ kpis.open }}</UBadge>
                  <UBadge color="success" variant="subtle">Bewertet: {{ kpis.rated }}</UBadge>
                  <UBadge v-if="kpis.hidden" color="error" variant="subtle"
                    >Ausgeblendet: {{ kpis.hidden }}</UBadge
                  >
                  <UBadge v-if="kpis.average" color="info" variant="subtle">Ø {{ kpis.average }} / 5</UBadge>
                </div>
                <div class="flex flex-wrap gap-2">
                  <ExportButton format="csv" :disabled="!filteredRows.length" @click="exportCsv"
                    >CSV</ExportButton
                  >
                  <ExportButton format="json" :disabled="!filteredRows.length" @click="exportJson"
                    >JSON</ExportButton
                  >
                </div>
              </div>
              <div class="grid gap-2 sm:grid-cols-[1fr_13rem]">
                <SearchField
                  v-model="search"
                  label="Kurse oder Lehrkräfte suchen"
                  placeholder="Kurs, Lehrkraft oder Kommentar"
                  maxlength="120"
                />
                <USelect
                  :model-value="toSelectValue(sort)"
                  :items="sortItems"
                  value-key="value"
                  label-key="label"
                  aria-label="Sortierung"
                  class="w-full"
                  @update:model-value="onSortChange"
                />
              </div>
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex flex-wrap gap-1.5" role="group" aria-label="Bewertungsstatus">
                  <UButton
                    v-for="pill in filterPills"
                    :key="pill.value"
                    type="button"
                    size="sm"
                    class="rounded-full"
                    :color="statusFilter === pill.value ? 'primary' : 'neutral'"
                    :variant="statusFilter === pill.value ? 'solid' : 'outline'"
                    :aria-pressed="statusFilter === pill.value"
                    @click="statusFilter = pill.value"
                  >
                    {{ pill.label }}
                  </UButton>
                </div>
                <UButton
                  v-if="hasActiveFilters"
                  type="button"
                  size="sm"
                  color="neutral"
                  variant="ghost"
                  class="rounded-full"
                  @click="resetFilters"
                >
                  Filter zurücksetzen
                </UButton>
              </div>
            </UCard>
            <div v-if="!filteredRows.length" class="grid justify-items-center gap-2">
              <AsyncState state="empty" message="Keine Kurse entsprechen den aktuellen Filtern." />
              <UButton
                type="button"
                size="sm"
                color="neutral"
                variant="outline"
                class="rounded-full"
                @click="resetFilters"
              >
                Filter zurücksetzen
              </UButton>
            </div>
            <div v-else class="grid gap-4 lg:grid-cols-2">
              <CourseRating
                v-for="row in filteredRows"
                :key="rowKey(row)"
                :course="row"
                :disabled="busy || !!warning"
                @change="review(row, $event)"
              />
            </div>
          </template>
        </div>
      </template>
      <template #received>
        <div class="grid gap-6">
          <AsyncState v-if="receivedLoading && !received" state="loading" variant="cards" />
          <AsyncState v-else-if="receivedError" :state="receivedError" @retry="loadReceived" />
          <AsyncState
            v-else-if="!received?.length"
            state="empty"
            message="Noch keine Bewertungen für deine Kurse vorhanden."
          />
          <template v-else>
            <UCard
              :class="portalCardClass({ accent: 'peach' })"
              :ui="{ body: 'flex flex-wrap items-center justify-between gap-3 p-4' }"
            >
              <div class="flex flex-wrap items-center gap-2">
                <UBadge v-if="receivedKpis.average" color="info" variant="subtle" class="tabular-nums">
                  Ø {{ receivedKpis.average }} / 5
                </UBadge>
                <UBadge color="neutral" variant="outline" class="tabular-nums">
                  {{ receivedKpis.count }} Bewertung{{ receivedKpis.count === 1 ? '' : 'en' }}
                </UBadge>
              </div>
              <div class="flex flex-wrap items-center gap-2 text-xs text-muted-foreground tabular-nums">
                <span v-for="bucket in receivedKpis.buckets" :key="bucket.stars">
                  {{ bucket.stars }}★: {{ bucket.count }}
                </span>
              </div>
            </UCard>
            <div class="grid gap-4 lg:grid-cols-2">
              <UCard
                v-for="item in received"
                :key="item.id"
                :class="[portalCardClass({ accent: 'pink' }), 'min-w-0']"
                :ui="{ body: 'grid min-w-0 content-start gap-2 p-5 text-sm' }"
              >
                <header class="flex flex-wrap items-start justify-between gap-2">
                  <div class="min-w-0">
                    <h3 class="font-display font-semibold wrap-anywhere">
                      {{ item.course_title || 'Kursbewertung' }}
                    </h3>
                    <p v-if="item.created_at" class="text-xs text-muted-foreground tabular-nums">
                      {{ formatDateDe(item.created_at) }}
                    </p>
                  </div>
                  <div class="inline-flex items-center gap-0.5" :aria-label="`${item.rating} von 5 Sternen`">
                    <UIcon
                      v-for="n in 5"
                      :key="n"
                      name="i-lucide-star"
                      class="size-4"
                      :class="n <= item.rating ? 'text-warning' : 'text-muted-foreground/40'"
                      aria-hidden="true"
                    />
                  </div>
                </header>
                <p v-if="item.comment" class="whitespace-pre-line wrap-anywhere">{{ item.comment }}</p>
                <p v-else class="text-xs text-muted-foreground">Kein Kommentar hinterlassen.</p>
              </UCard>
            </div>
          </template>
        </div>
      </template>
    </UTabs>
    <template v-else>
      <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
      <AsyncState v-if="!value" :state="status" variant="cards" @retry="reload" />
      <AsyncState v-else-if="!value.length" state="empty" message="Zurzeit kannst du keine Kurse bewerten." />
      <template v-else>
        <UCard :class="portalCardClass({ accent: 'pink' })" :ui="{ body: 'grid gap-3 p-4' }">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex flex-wrap items-center gap-1.5 text-xs tabular-nums">
              <UBadge color="neutral" variant="outline">Gesamt: {{ kpis.total }}</UBadge>
              <UBadge color="warning" variant="subtle">Offen: {{ kpis.open }}</UBadge>
              <UBadge color="success" variant="subtle">Bewertet: {{ kpis.rated }}</UBadge>
              <UBadge v-if="kpis.hidden" color="error" variant="subtle"
                >Ausgeblendet: {{ kpis.hidden }}</UBadge
              >
              <UBadge v-if="kpis.average" color="info" variant="subtle">Ø {{ kpis.average }} / 5</UBadge>
            </div>
            <div class="flex flex-wrap gap-2">
              <ExportButton format="csv" :disabled="!filteredRows.length" @click="exportCsv"
                >CSV</ExportButton
              >
              <ExportButton format="json" :disabled="!filteredRows.length" @click="exportJson"
                >JSON</ExportButton
              >
            </div>
          </div>
          <div class="grid gap-2 sm:grid-cols-[1fr_13rem]">
            <SearchField
              v-model="search"
              label="Kurse oder Lehrkräfte suchen"
              placeholder="Kurs, Lehrkraft oder Kommentar"
              maxlength="120"
            />
            <USelect
              :model-value="toSelectValue(sort)"
              :items="sortItems"
              value-key="value"
              label-key="label"
              aria-label="Sortierung"
              class="w-full"
              @update:model-value="onSortChange"
            />
          </div>
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex flex-wrap gap-1.5" role="group" aria-label="Bewertungsstatus">
              <UButton
                v-for="pill in filterPills"
                :key="pill.value"
                type="button"
                size="sm"
                class="rounded-full"
                :color="statusFilter === pill.value ? 'primary' : 'neutral'"
                :variant="statusFilter === pill.value ? 'solid' : 'outline'"
                :aria-pressed="statusFilter === pill.value"
                @click="statusFilter = pill.value"
              >
                {{ pill.label }}
              </UButton>
            </div>
            <UButton
              v-if="hasActiveFilters"
              type="button"
              size="sm"
              color="neutral"
              variant="ghost"
              class="rounded-full"
              @click="resetFilters"
            >
              Filter zurücksetzen
            </UButton>
          </div>
        </UCard>
        <div v-if="!filteredRows.length" class="grid justify-items-center gap-2">
          <AsyncState state="empty" message="Keine Kurse entsprechen den aktuellen Filtern." />
          <UButton
            type="button"
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            @click="resetFilters"
          >
            Filter zurücksetzen
          </UButton>
        </div>
        <div v-else class="grid gap-4 lg:grid-cols-2">
          <CourseRating
            v-for="row in filteredRows"
            :key="rowKey(row)"
            :course="row"
            :disabled="busy || !!warning"
            @change="review(row, $event)"
          />
        </div>
      </template>
    </template>
  </section>
</template>
