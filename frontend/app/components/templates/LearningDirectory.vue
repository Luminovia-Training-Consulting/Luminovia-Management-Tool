<script setup lang="ts">
import {
  BookOpen,
  Building2,
  CalendarDays,
  ClipboardList,
  Download,
  FolderOpen,
  UserRound,
  X,
} from 'lucide-vue-next'
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
const CourseCreator = defineAsyncComponent(() => import('./CourseCreator.vue'))
const CourseArchive = defineAsyncComponent(() => import('./CourseArchive.vue'))
import { draftOptions } from '~/lib/academy-courses'
import { useCourseQuery } from '~/composables/useCourseQuery'
import AsyncState from '~/components/molecules/AsyncState.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import { readLearning, type LearningCursor } from '~/lib/course-learning'
import { courseTime } from '~/lib/course-library'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { featureAccent } from '~/lib/feature-accents'
import type { Installation } from '~/lib/installation'
const props = defineProps<{ installation: Installation }>()
const { value: academyOptions } = useCourseQuery(
  () => (props.installation.academy && props.installation.writable ? 'create' : ''),
  (ctx) => draftOptions(ctx, props.installation, '', ''),
  { cacheKey: 'learning:draft-options' },
)
const search = ref('')
const orgFilter = ref('all')
const statusFilter = ref<'all' | 'lms' | 'basic' | 'upcoming' | 'running' | 'completed'>('all')
const sortBy = ref<'default' | 'title-asc' | 'title-desc' | 'start-asc' | 'start-desc' | 'progress'>(
  'default',
)
const filter = shallowRef({ text: '', pages: [null] as LearningCursor[] })
let searchTimer: ReturnType<typeof setTimeout> | undefined
onScopeDispose(() => {
  if (searchTimer) clearTimeout(searchTimer)
})
watch(search, (next) => {
  if (searchTimer) clearTimeout(searchTimer)
  const trimmed = next.trim()
  if (!trimmed) {
    if (filter.value.text) filter.value = { text: '', pages: [null] }
    return
  }
  searchTimer = setTimeout(() => {
    if (filter.value.text !== trimmed) filter.value = { text: trimmed, pages: [null] }
  }, 250)
})
const { value, status, reload } = useCourseQuery(
  () => JSON.stringify(filter.value),
  (ctx) => readLearning(ctx, filter.value.text, filter.value.pages.at(-1), props.installation),
  { cacheKey: 'learning:directory' },
)
const orgOptions = computed(() => {
  const names = new Set<string>()
  for (const row of value.value?.items ?? []) {
    if (row.organisation_name) names.add(row.organisation_name)
  }
  return [...names].sort((a, b) => a.localeCompare(b, 'de'))
})
const filteredItems = computed(() => {
  const rows = (value.value?.items ?? []).filter((row) => {
    if (orgFilter.value !== 'all' && row.organisation_name !== orgFilter.value) return false
    if (statusFilter.value === 'lms' && !row.lms_enabled) return false
    if (statusFilter.value === 'basic' && row.lms_enabled) return false
    if (statusFilter.value === 'upcoming' && row.elapsed_session_count > 0) return false
    if (
      statusFilter.value === 'running' &&
      (row.elapsed_session_count === 0 || row.elapsed_session_count >= row.session_count)
    )
      return false
    if (
      statusFilter.value === 'completed' &&
      (row.session_count === 0 || row.elapsed_session_count < row.session_count)
    )
      return false
    return true
  })
  const sorted = [...rows]
  if (sortBy.value === 'title-asc') sorted.sort((a, b) => a.title.localeCompare(b.title, 'de'))
  else if (sortBy.value === 'title-desc') sorted.sort((a, b) => b.title.localeCompare(a.title, 'de'))
  else if (sortBy.value === 'start-asc')
    sorted.sort(
      (a, b) =>
        (a.starts_at ? Date.parse(a.starts_at) : Number.POSITIVE_INFINITY) -
        (b.starts_at ? Date.parse(b.starts_at) : Number.POSITIVE_INFINITY),
    )
  else if (sortBy.value === 'start-desc')
    sorted.sort(
      (a, b) => (b.starts_at ? Date.parse(b.starts_at) : 0) - (a.starts_at ? Date.parse(a.starts_at) : 0),
    )
  else if (sortBy.value === 'progress')
    sorted.sort((a, b) => {
      const pa = a.session_count ? a.elapsed_session_count / a.session_count : 0
      const pb = b.session_count ? b.elapsed_session_count / b.session_count : 0
      return pb - pa || a.title.localeCompare(b.title, 'de')
    })
  return sorted
})
function clearAllFilters() {
  if (searchTimer) clearTimeout(searchTimer)
  search.value = ''
  orgFilter.value = 'all'
  statusFilter.value = 'all'
  sortBy.value = 'default'
  filter.value = { text: '', pages: [null] }
}
function page(next?: LearningCursor) {
  const { text, pages } = filter.value
  filter.value = { text, pages: next ? [...pages, next] : pages.slice(0, -1) }
}
function exportCsv() {
  if (!filteredItems.value.length) return
  downloadCsv(
    'luminovia-kurse.csv',
    [
      'Titel',
      'Organisation',
      'LMS',
      'Lehrkräfte',
      'Beginn',
      'Zeitzone',
      'Vergangene Termine',
      'Termine gesamt',
    ],
    filteredItems.value.map((row) => [
      row.title,
      row.organisation_name ?? '',
      row.lms_enabled ? 'Aktiv' : 'Basis',
      row.instructor_names.join(', '),
      row.starts_at ? courseTime(row.starts_at, row.time_zone) : '',
      row.time_zone,
      row.elapsed_session_count,
      row.session_count,
    ]),
  )
}
function exportJson() {
  if (!filteredItems.value.length) return
  saveBlob(
    new Blob([JSON.stringify(filteredItems.value, null, 2)], { type: 'application/json;charset=utf-8' }),
    'luminovia-kurse.json',
  )
}
</script>
<template>
  <div v-if="academyOptions" class="flex flex-wrap gap-2">
    <CourseCreator :flags="installation" :initial-options="academyOptions" @created="reload" />
    <CourseArchive @changed="reload" />
  </div>
  <Card accent="blue" class="grid gap-3 rounded-2xl p-4">
    <form
      class="flex flex-wrap items-end gap-2"
      @submit.prevent="filter = { text: search.trim(), pages: [null] }"
    >
      <SearchField
        v-model="search"
        class="min-w-48 flex-1"
        label="Kurse suchen"
        placeholder="Kurs suchen"
        maxlength="120"
      />
      <Button v-if="search" type="button" variant="ghost" size="sm" shape="pill" @click="search = ''">
        <X class="size-3.5" aria-hidden="true" />
        Leeren
      </Button>
      <Button type="submit" shape="pill">Suchen</Button>
    </form>
    <div class="flex flex-wrap items-center gap-2">
      <Select
        v-if="orgOptions.length"
        v-model="orgFilter"
        aria-label="Organisation filtern"
        class="w-auto min-w-40"
      >
        <option value="all">Alle Organisationen</option>
        <option v-for="name in orgOptions" :key="name" :value="name">{{ name }}</option>
      </Select>
      <Select v-model="statusFilter" aria-label="Status filtern" class="w-auto min-w-40">
        <option value="all">Alle Status</option>
        <option value="lms">LMS aktiv</option>
        <option value="basic">Basis</option>
        <option value="upcoming">Anstehend</option>
        <option value="running">Laufend</option>
        <option value="completed">Abgeschlossen</option>
      </Select>
      <Select v-model="sortBy" aria-label="Kurse sortieren" class="w-auto min-w-40">
        <option value="default">Standardreihenfolge</option>
        <option value="title-asc">Titel (A–Z)</option>
        <option value="title-desc">Titel (Z–A)</option>
        <option value="start-asc">Beginn (bald zuerst)</option>
        <option value="start-desc">Beginn (später zuerst)</option>
        <option value="progress">Fortschritt (%)</option>
      </Select>
      <Button
        v-if="search || orgFilter !== 'all' || statusFilter !== 'all' || sortBy !== 'default'"
        type="button"
        variant="ghost"
        size="sm"
        shape="pill"
        @click="clearAllFilters"
      >
        Zurücksetzen
      </Button>
      <div v-if="filteredItems.length" class="ml-auto flex flex-wrap gap-1.5">
        <Button type="button" variant="outline" size="sm" shape="pill" @click="exportCsv">
          <Download class="size-3.5" aria-hidden="true" />
          CSV
        </Button>
        <Button type="button" variant="outline" size="sm" shape="pill" @click="exportJson">
          <Download class="size-3.5" aria-hidden="true" />
          JSON
        </Button>
      </div>
    </div>
  </Card>
  <AsyncState v-if="value === undefined" :state="status" @retry="reload" />
  <AsyncState v-else-if="!value" state="empty" message="Das LMS ist für diese Installation deaktiviert." />
  <template v-else>
    <div v-if="filteredItems.length" class="flex flex-wrap items-center justify-between gap-2 text-sm">
      <p class="text-muted-foreground tabular-nums" aria-live="polite">
        {{ filteredItems.length }} {{ filteredItems.length === 1 ? 'Kurs' : 'Kurse' }} auf dieser Seite
      </p>
      <Badge :variant="installation.lms || installation.academy ? 'success' : 'secondary'">
        {{ installation.academy ? 'Akademie' : installation.lms ? 'LMS aktiv' : 'Basis' }}
      </Badge>
    </div>
    <AsyncState v-if="!filteredItems.length" state="empty" message="Keine passenden Kurse gefunden." />
    <div class="grid gap-4 md:grid-cols-2 xl:grid-cols-3">
      <Card
        v-for="row in filteredItems"
        :key="row.id"
        :accent="featureAccent(row.id).tone"
        interactive
        class="list-row-virtual flex min-w-0 flex-col gap-3.5 rounded-2xl wrap-anywhere text-sm"
      >
        <div class="flex flex-wrap items-center gap-2">
          <Badge v-if="row.organisation_name" variant="secondary">
            <Building2 class="size-3.5" aria-hidden="true" />
            {{ row.organisation_name }}
          </Badge>
          <Badge :variant="row.lms_enabled ? 'success' : 'outline'">
            {{ row.lms_enabled ? 'LMS aktiv' : 'Basis' }}
          </Badge>
        </div>
        <div class="space-y-1">
          <h3 class="font-display text-lg leading-snug font-semibold tracking-tight">{{ row.title }}</h3>
          <p v-if="row.instructor_names.length" class="flex items-center gap-1.5 text-muted-foreground">
            <UserRound class="size-3.5 shrink-0 text-tone" aria-hidden="true" />
            <span>{{ row.instructor_names.join(', ') }}</span>
          </p>
        </div>
        <p v-if="row.starts_at" class="flex items-center gap-1.5 text-xs text-muted-foreground tabular-nums">
          <CalendarDays class="size-3.5 shrink-0 text-tone" aria-hidden="true" />
          <span>{{ courseTime(row.starts_at, row.time_zone) }} · {{ row.time_zone }}</span>
        </p>
        <div v-if="row.lms_enabled" class="grid gap-1.5">
          <div class="flex items-center justify-between gap-2 text-xs text-muted-foreground">
            <span>Fortschritt</span>
            <span class="tabular-nums"
              >{{ row.elapsed_session_count }} von {{ row.session_count }} Terminen vergangen</span
            >
          </div>
          <progress
            :value="row.elapsed_session_count"
            :max="Math.max(row.session_count, 1)"
            :aria-label="'Fortschritt ' + row.title"
            class="h-2 w-full overflow-hidden rounded-full bg-surface-muted [&::-moz-progress-bar]:rounded-full [&::-moz-progress-bar]:bg-tone [&::-webkit-progress-bar]:rounded-full [&::-webkit-progress-bar]:bg-surface-muted [&::-webkit-progress-value]:rounded-full [&::-webkit-progress-value]:bg-tone"
          />
        </div>
        <div class="mt-auto flex flex-wrap gap-2 pt-1">
          <Button v-if="row.lms_enabled || installation.academy" as-child size="sm" shape="pill"
            ><NuxtLink :to="{ path: '/lms', query: { run: row.id } }"
              ><BookOpen class="size-4" aria-hidden="true" />Unterricht</NuxtLink
            ></Button
          >
          <Button v-if="row.lms_enabled" as-child size="sm" variant="tinted" shape="pill"
            ><NuxtLink :to="{ path: '/lms', query: { run: row.id, section: 'assignments' } }"
              ><ClipboardList class="size-4" aria-hidden="true" />Aufgaben</NuxtLink
            ></Button
          >
          <Button as-child size="sm" variant="outline" shape="pill"
            ><NuxtLink :to="{ path: '/lms', query: { run: row.id, section: 'materials' } }"
              ><FolderOpen class="size-4" aria-hidden="true" />Materialien</NuxtLink
            ></Button
          >
        </div>
      </Card>
    </div>
    <nav
      v-if="filter.pages.length > 1 || value.next_cursor"
      class="flex items-center justify-between gap-2"
      aria-label="Kursseiten"
    >
      <Button variant="outline" shape="pill" :disabled="filter.pages.length === 1" @click="page()"
        >Zurück</Button
      >
      <span class="text-sm font-medium text-muted-foreground tabular-nums"
        >Seite {{ filter.pages.length }}</span
      >
      <Button variant="outline" shape="pill" :disabled="!value.next_cursor" @click="page(value.next_cursor)"
        >Weiter</Button
      >
    </nav>
  </template>
</template>
