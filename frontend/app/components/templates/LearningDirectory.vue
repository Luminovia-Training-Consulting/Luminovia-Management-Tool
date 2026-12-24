<script setup lang="ts">
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
const CourseCreator = defineAsyncComponent(() => import('./CourseCreator.vue'))
const CourseArchive = defineAsyncComponent(() => import('./CourseArchive.vue'))
import { draftOptions } from '~/lib/academy-courses'
import { useCourseQuery } from '~/composables/useCourseQuery'
import AsyncState from '~/components/molecules/AsyncState.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { readLearning, type LearningCursor } from '~/lib/course-learning'
import { courseTime } from '~/lib/course-library'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { featureAccent } from '~/lib/feature-accents'
import type { Installation } from '~/lib/installation'
import { portalCardClass } from '~/lib/tones'
const props = defineProps<{ installation: Installation }>()
const { value: academyOptions } = useCourseQuery(
  () => (props.installation.academy && props.installation.writable ? 'create' : ''),
  (ctx) => draftOptions(ctx, props.installation, '', ''),
  { cacheKey: 'learning:draft-options' },
)
type StatusFilter = 'all' | 'lms' | 'basic' | 'upcoming' | 'running' | 'completed'
type SortBy = 'default' | 'title-asc' | 'title-desc' | 'start-asc' | 'start-desc' | 'progress'
const statusFilterItems: Array<{ label: string; value: StatusFilter }> = [
  { label: 'Alle Status', value: 'all' },
  { label: 'LMS aktiv', value: 'lms' },
  { label: 'Basis', value: 'basic' },
  { label: 'Anstehend', value: 'upcoming' },
  { label: 'Laufend', value: 'running' },
  { label: 'Abgeschlossen', value: 'completed' },
]
const sortSelectItems: Array<{ label: string; value: SortBy }> = [
  { label: 'Standardreihenfolge', value: 'default' },
  { label: 'Titel (A–Z)', value: 'title-asc' },
  { label: 'Titel (Z–A)', value: 'title-desc' },
  { label: 'Beginn (bald zuerst)', value: 'start-asc' },
  { label: 'Beginn (später zuerst)', value: 'start-desc' },
  { label: 'Fortschritt (%)', value: 'progress' },
]
const search = ref('')
const orgFilter = ref('all')
const statusFilter = ref<StatusFilter>('all')
const sortBy = ref<SortBy>('default')
function onStatusFilterChange(next: unknown) {
  if (
    next === 'all' ||
    next === 'lms' ||
    next === 'basic' ||
    next === 'upcoming' ||
    next === 'running' ||
    next === 'completed'
  ) {
    statusFilter.value = next
  }
}
function onSortByChange(next: unknown) {
  if (
    next === 'default' ||
    next === 'title-asc' ||
    next === 'title-desc' ||
    next === 'start-asc' ||
    next === 'start-desc' ||
    next === 'progress'
  ) {
    sortBy.value = next
  }
}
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
const orgSelectItems = computed(() => [
  { label: 'Alle Organisationen', value: 'all' },
  ...orgOptions.value.map((name) => ({ label: name, value: name })),
])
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
  <UCard
    :class="[portalCardClass({ accent: 'blue' }), 'rounded-2xl']"
    :ui="{ body: 'grid gap-3 p-4 sm:p-4' }"
  >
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
      <UButton
        v-if="search"
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        icon="i-lucide-x"
        class="rounded-full"
        @click="search = ''"
      >
        Leeren
      </UButton>
      <UButton type="submit" color="primary" variant="solid" class="rounded-full">Suchen</UButton>
    </form>
    <div class="flex flex-wrap items-center gap-2">
      <USelect
        v-if="orgOptions.length"
        :model-value="orgFilter"
        :items="orgSelectItems"
        value-key="value"
        label-key="label"
        aria-label="Organisation filtern"
        class="w-auto min-w-40"
        @update:model-value="orgFilter = String($event ?? 'all')"
      />
      <USelect
        :model-value="statusFilter"
        :items="statusFilterItems"
        value-key="value"
        label-key="label"
        aria-label="Status filtern"
        class="w-auto min-w-40"
        @update:model-value="onStatusFilterChange"
      />
      <USelect
        :model-value="sortBy"
        :items="sortSelectItems"
        value-key="value"
        label-key="label"
        aria-label="Kurse sortieren"
        class="w-auto min-w-40"
        @update:model-value="onSortByChange"
      />
      <UButton
        v-if="search || orgFilter !== 'all' || statusFilter !== 'all' || sortBy !== 'default'"
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        class="rounded-full"
        @click="clearAllFilters"
      >
        Zurücksetzen
      </UButton>
      <div v-if="filteredItems.length" class="ml-auto flex flex-wrap gap-1.5">
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          @click="exportCsv"
        >
          CSV
        </UButton>
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          @click="exportJson"
        >
          JSON
        </UButton>
      </div>
    </div>
  </UCard>
  <AsyncState v-if="value === undefined" :state="status" @retry="reload" />
  <AsyncState v-else-if="!value" state="empty" message="Das LMS ist für diese Installation deaktiviert." />
  <template v-else>
    <div v-if="filteredItems.length" class="flex flex-wrap items-center justify-between gap-2 text-sm">
      <p class="text-muted-foreground tabular-nums" aria-live="polite">
        {{ filteredItems.length }} {{ filteredItems.length === 1 ? 'Kurs' : 'Kurse' }} auf dieser Seite
      </p>
      <UBadge
        :color="installation.lms || installation.academy ? 'success' : 'neutral'"
        :variant="installation.lms || installation.academy ? 'subtle' : 'soft'"
      >
        {{ installation.academy ? 'Akademie' : installation.lms ? 'LMS aktiv' : 'Basis' }}
      </UBadge>
    </div>
    <AsyncState v-if="!filteredItems.length" state="empty" message="Keine passenden Kurse gefunden." />
    <div class="grid gap-4 md:grid-cols-2 xl:grid-cols-3">
      <UCard
        v-for="row in filteredItems"
        :key="row.id"
        :class="[
          portalCardClass({ accent: featureAccent(row.id).tone, interactive: true }),
          'list-row-virtual flex min-w-0 flex-col rounded-2xl wrap-anywhere text-sm',
        ]"
        :ui="{ body: 'flex min-w-0 flex-1 flex-col gap-3.5' }"
      >
        <div class="flex flex-wrap items-center gap-2">
          <UBadge v-if="row.organisation_name" color="neutral" variant="soft" icon="i-lucide-building-2">
            {{ row.organisation_name }}
          </UBadge>
          <UBadge
            :color="row.lms_enabled ? 'success' : 'neutral'"
            :variant="row.lms_enabled ? 'subtle' : 'outline'"
          >
            {{ row.lms_enabled ? 'LMS aktiv' : 'Basis' }}
          </UBadge>
        </div>
        <div class="space-y-1">
          <h3 class="font-display text-lg leading-snug font-semibold tracking-tight">{{ row.title }}</h3>
          <p v-if="row.instructor_names.length" class="flex items-center gap-1.5 text-muted-foreground">
            <UIcon name="i-lucide-user-round" class="size-3.5 shrink-0 text-tone" aria-hidden="true" />
            <span>{{ row.instructor_names.join(', ') }}</span>
          </p>
        </div>
        <p v-if="row.starts_at" class="flex items-center gap-1.5 text-xs text-muted-foreground tabular-nums">
          <UIcon name="i-lucide-calendar-days" class="size-3.5 shrink-0 text-tone" aria-hidden="true" />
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
          <UButton
            v-if="row.lms_enabled || installation.academy"
            :to="{ path: '/lms', query: { run: row.id } }"
            color="primary"
            variant="solid"
            size="sm"
            icon="i-lucide-book-open"
            class="rounded-full"
          >
            Unterricht
          </UButton>
          <UButton
            v-if="row.lms_enabled"
            :to="{ path: '/lms', query: { run: row.id, section: 'assignments' } }"
            color="primary"
            variant="soft"
            size="sm"
            icon="i-lucide-clipboard-list"
            class="rounded-full"
          >
            Aufgaben
          </UButton>
          <UButton
            :to="{ path: '/lms', query: { run: row.id, section: 'materials' } }"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-folder-open"
            class="rounded-full"
          >
            Materialien
          </UButton>
        </div>
      </UCard>
    </div>
    <nav
      v-if="filter.pages.length > 1 || value.next_cursor"
      class="flex items-center justify-between gap-2"
      aria-label="Kursseiten"
    >
      <UButton
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="filter.pages.length === 1"
        @click="page()"
        >Zurück</UButton
      >
      <span class="text-sm font-medium text-muted-foreground tabular-nums"
        >Seite {{ filter.pages.length }}</span
      >
      <UButton
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="!value.next_cursor"
        @click="page(value.next_cursor)"
        >Weiter</UButton
      >
    </nav>
  </template>
</template>
