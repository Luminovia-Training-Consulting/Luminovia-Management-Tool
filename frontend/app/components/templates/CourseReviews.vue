<script setup lang="ts">
import { computed, ref } from 'vue'
import ExportButton from '~/components/atoms/ExportButton.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import CourseRating from '~/components/organisms/CourseRating.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { readReviews, changeReview, type ReviewChange, type OwnReview } from '~/lib/course-learning'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { deCollator } from '~/lib/format-cache'

type ReviewFilter = 'all' | 'open' | 'rated' | 'hidden'
type ReviewSort = 'date_desc' | 'date_asc' | 'title_asc' | 'rating_desc'

const { value, status, reload, save, busy, notice, warning } = useCourseQuery(() => 'reviews', readReviews)
const search = ref('')
const statusFilter = ref<ReviewFilter>('all')
const sort = ref<ReviewSort>('date_desc')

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
      title="Lehrkräfte bewerten"
      description="Rückmeldungen zu abgeschlossenen Kursen abgeben, aktualisieren oder zurückziehen."
    />
    <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
    <AsyncState v-if="!value" :state="status" @retry="reload" />
    <AsyncState v-else-if="!value.length" state="empty" message="Zurzeit kannst du keine Kurse bewerten." />
    <template v-else>
      <Card accent="pink" class="grid gap-3 rounded-2xl p-4">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex flex-wrap items-center gap-1.5 text-xs tabular-nums">
            <Badge variant="neutral">Gesamt: {{ kpis.total }}</Badge>
            <Badge variant="warning">Offen: {{ kpis.open }}</Badge>
            <Badge variant="success">Bewertet: {{ kpis.rated }}</Badge>
            <Badge v-if="kpis.hidden" variant="destructive">Ausgeblendet: {{ kpis.hidden }}</Badge>
            <Badge v-if="kpis.average" variant="info">Ø {{ kpis.average }} / 5</Badge>
          </div>
          <div class="flex flex-wrap gap-2">
            <ExportButton format="csv" :disabled="!filteredRows.length" @click="exportCsv">CSV</ExportButton>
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
          <Select v-model="sort" aria-label="Sortierung">
            <option value="date_desc">Kursende: Neueste zuerst</option>
            <option value="date_asc">Kursende: Älteste zuerst</option>
            <option value="title_asc">Titel: A–Z</option>
            <option value="rating_desc">Bewertung: Höchste zuerst</option>
          </Select>
        </div>
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex flex-wrap gap-1.5" role="group" aria-label="Bewertungsstatus">
            <Button
              v-for="pill in filterPills"
              :key="pill.value"
              type="button"
              size="sm"
              shape="pill"
              :variant="statusFilter === pill.value ? 'default' : 'outline'"
              :aria-pressed="statusFilter === pill.value"
              @click="statusFilter = pill.value"
            >
              {{ pill.label }}
            </Button>
          </div>
          <Button
            v-if="hasActiveFilters"
            type="button"
            size="sm"
            variant="ghost"
            shape="pill"
            @click="resetFilters"
          >
            Filter zurücksetzen
          </Button>
        </div>
      </Card>
      <div v-if="!filteredRows.length" class="grid justify-items-center gap-2">
        <AsyncState state="empty" message="Keine Kurse entsprechen den aktuellen Filtern." />
        <Button type="button" size="sm" variant="outline" shape="pill" @click="resetFilters">
          Filter zurücksetzen
        </Button>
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
  </section>
</template>
