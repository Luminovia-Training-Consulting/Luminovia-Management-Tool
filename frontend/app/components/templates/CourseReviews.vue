<script setup lang="ts">
import type { TabsItem } from '@nuxt/ui'
import { computed, ref, watch } from 'vue'
import ExportButton from '~/components/atoms/ExportButton.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import CourseRating from '~/components/organisms/CourseRating.vue'
import CourseReceivedReviews from '~/components/organisms/CourseReceivedReviews.vue'
import { useCourseReceivedReviews } from '~/composables/courses/useCourseReceivedReviews'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { readReviews, changeReview, type ReviewChange, type OwnReview } from '~/lib/course-learning'
import { downloadCsv, downloadJson } from '~/lib/csv-export'
import { deCollator } from '~/lib/format-cache'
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
const filterPills: { value: ReviewFilter; label: string }[] = [
  { value: 'all', label: 'Alle' },
  { value: 'open', label: 'Offen' },
  { value: 'rated', label: 'Bewertet' },
  { value: 'hidden', label: 'Ausgeblendet' },
]

const { roles } = useSessionRoles()
const hasLecturerRole = computed(() =>
  roles.value.some((role) => role === 'lecturer' || role === 'senior_lecturer'),
)

const activeTab = ref('given')
const tabItems = computed<TabsItem[]>(() => [
  { value: 'given', label: 'Abgegebene Bewertungen' },
  ...(hasLecturerRole.value ? [{ value: 'received', label: 'Erhaltene Bewertungen' }] : []),
])
watch(tabItems, (items) => {
  if (!items.some((item) => item.value === activeTab.value)) activeTab.value = 'given'
})

const {
  received,
  receivedLoading,
  receivedExporting,
  receivedError,
  receivedSearch,
  receivedFilter,
  receivedSort,
  filteredReceived,
  loadReceived,
  exportReceivedCsv,
} = useCourseReceivedReviews(activeTab, hasLecturerRole)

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
  return [...matched].sort((a, b) => {
    switch (sort.value) {
      case 'date_asc':
        return a.ends_at.localeCompare(b.ends_at)
      case 'title_asc':
        return deCollator.compare(a.title, b.title)
      case 'rating_desc':
        return (activeReview(b)?.rating ?? 0) - (activeReview(a)?.rating ?? 0)
      default:
        return b.ends_at.localeCompare(a.ends_at)
    }
  })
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
  downloadJson(filteredRows.value, 'luminovia-bewertungen.json')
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
      :content="false"
      aria-label="Bewertungsbereiche"
    />

    <div v-if="!hasLecturerRole || activeTab === 'given'" class="grid gap-6">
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
                >{{ pill.label }}</UButton
              >
            </div>
            <UButton
              v-if="hasActiveFilters"
              type="button"
              size="sm"
              color="neutral"
              variant="ghost"
              class="rounded-full"
              @click="resetFilters"
              >Filter zurücksetzen</UButton
            >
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
            >Filter zurücksetzen</UButton
          >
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

    <CourseReceivedReviews
      v-else
      v-model:search="receivedSearch"
      v-model:filter="receivedFilter"
      v-model:sort="receivedSort"
      :reviews="received"
      :filtered-reviews="filteredReceived"
      :loading="receivedLoading"
      :exporting="receivedExporting"
      :error="receivedError"
      @retry="loadReceived"
      @export-csv="exportReceivedCsv"
    />
  </section>
</template>
