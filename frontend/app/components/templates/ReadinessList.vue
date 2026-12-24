<script setup lang="ts">
import { CalendarDays, ClipboardCheck, Download, ExternalLink, Hourglass } from 'lucide-vue-next'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import {
  readinessOverview,
  progressLabels,
  checkLabels,
  type ReadinessOverviewItem,
} from '~/lib/course-readiness'
import { coursePage, courseRequest, courseTime, courseTitle, type CourseSummary } from '~/lib/course-library'
import { downloadCsv } from '~/lib/csv-export'
import { accentCardClass, featureAccent } from '~/lib/feature-accents'
import { cn } from '~/lib/utils'
import ProgressRing from '~/components/atoms/ProgressRing.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Select from '~/components/ui/Select.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const portal = usePortal()
const { session } = usePortalAuth()
const past = ref(false)
const own = ref(false)
const search = ref('')
const statusFilter = ref<'all' | 'ready' | 'attention_required' | 'blocked' | 'completed'>('all')
const companyFilter = ref('all')
const sortBy = ref<'deadline' | 'date' | 'percentage' | 'title'>('deadline')
const { value, status, reload } = useCourseQuery(
  () => String(past.value),
  (ctx) => readinessOverview(ctx, past.value),
)
const needsFallback = computed(() => Array.isArray(value.value) && value.value.length === 0)
const { roles } = useSessionRoles(() => needsFallback.value)
const isClient = computed(() => roles.value.includes('client'))
const fallbackRuns = shallowRef<CourseSummary[]>([])
const fallbackLoading = ref(false)
let fallbackController: AbortController | undefined

watch(
  [needsFallback, isClient, () => session.value?.user.id],
  async ([empty, client, userId]) => {
    fallbackController?.abort()
    fallbackController = undefined
    fallbackRuns.value = []
    fallbackLoading.value = false
    if (!empty || !client || !userId || !portal) return
    const controller = new AbortController()
    fallbackController = controller
    fallbackLoading.value = true
    try {
      const { data, error } = await portal
        .rpc('course_library', courseRequest(userId, undefined, false))
        .abortSignal(controller.signal)
      if (controller.signal.aborted || error) return
      fallbackRuns.value = coursePage(data)
    } catch {
      // Leave fallback list empty; normal empty state stays visible.
    } finally {
      if (!controller.signal.aborted) fallbackLoading.value = false
    }
  },
  { immediate: true },
)
onScopeDispose(() => fallbackController?.abort())

const companies = computed(() => {
  const names = new Set<string>()
  for (const item of value.value ?? []) {
    if (item.organisation_name) names.add(item.organisation_name)
  }
  return [...names].sort((a, b) => a.localeCompare(b, 'de'))
})

const rows = computed(() => {
  const list = value.value
  if (!list) return undefined
  const needle = search.value.trim().toLowerCase()
  const filtered = list.filter(
    (item) =>
      (!own.value || item.is_mine) &&
      (statusFilter.value === 'all' || item.status === statusFilter.value) &&
      (companyFilter.value === 'all' || item.organisation_name === companyFilter.value) &&
      [item.title, item.organisation_name].join(' ').toLowerCase().includes(needle),
  )
  return [...filtered].sort((a, b) => {
    if (sortBy.value === 'percentage') return a.percentage - b.percentage
    if (sortBy.value === 'title') return a.title.localeCompare(b.title, 'de')
    if (sortBy.value === 'date') {
      const ta = a.starts_at ? Date.parse(a.starts_at) : Number.POSITIVE_INFINITY
      const tb = b.starts_at ? Date.parse(b.starts_at) : Number.POSITIVE_INFINITY
      return ta - tb
    }
    const da = a.preparation_deadline ? Date.parse(a.preparation_deadline) : Number.POSITIVE_INFINITY
    const db = b.preparation_deadline ? Date.parse(b.preparation_deadline) : Number.POSITIVE_INFINITY
    return da - db
  })
})
const filteredFallbackRuns = computed(() => {
  const needle = search.value.trim().toLowerCase()
  return fallbackRuns.value.filter((run) =>
    [courseTitle(run), run.organisations?.name ?? ''].join(' ').toLowerCase().includes(needle),
  )
})
const hasExportableRows = computed(() =>
  Boolean(rows.value?.length || (isClient.value && filteredFallbackRuns.value.length)),
)
function exportReadinessCsv() {
  if (rows.value?.length) {
    downloadCsv(
      'luminovia-kursvorbereitung.csv',
      ['Kurs', 'Unternehmen', 'Status', 'Fortschritt (%)', 'Erledigt', 'Erforderlich', 'Start', 'Frist'],
      rows.value.map((row) => [
        row.title,
        row.organisation_name ?? '',
        progressLabels[row.status],
        row.percentage,
        row.completed_count,
        row.applicable_count,
        row.starts_at ? courseTime(row.starts_at, row.time_zone) : '',
        row.preparation_deadline ? courseTime(row.preparation_deadline, row.time_zone) : '',
      ]),
    )
    return
  }
  if (isClient.value && filteredFallbackRuns.value.length) {
    downloadCsv(
      'luminovia-kursvorbereitung.csv',
      ['Kurs', 'Unternehmen', 'Status', 'Start'],
      filteredFallbackRuns.value.map((run) => [
        courseTitle(run),
        run.organisations?.name ?? '',
        run.archived_at ? 'Archiviert' : run.published ? 'Veröffentlicht' : 'Entwurf',
        run.course_sessions[0] ? courseTime(run.course_sessions[0].starts_at, run.time_zone) : '',
      ]),
    )
  }
}
const responsibilities = {
  management: 'Verwaltung',
  company: 'Unternehmen',
  lecturer: 'Dozent:in',
  assignee: 'Zuständige Person',
}
function statusVariant(state: string) {
  if (state === 'ready') return 'success'
  if (state === 'blocked') return 'destructive'
  return 'warning'
}
function ringStroke(state: string) {
  if (state === 'ready' || state === 'completed') return 'stroke-success'
  if (state === 'blocked') return 'stroke-danger'
  return 'stroke-calendar-yellow'
}
function openChecks(row: ReadinessOverviewItem) {
  return row.checks.filter((check) => check.applicable && !check.complete)
}
</script>
<template>
  <Card accent="blue" class="flex flex-wrap items-center gap-3 rounded-2xl p-4">
    <SearchField
      v-model="search"
      class="min-w-40 flex-1"
      label="Kurs oder Firma"
      placeholder="Kurs oder Firma suchen"
    />
    <Select v-model="statusFilter" aria-label="Status filtern">
      <option value="all">Alle Status</option>
      <option value="ready">Bereit</option>
      <option value="attention_required">Prüfen</option>
      <option value="blocked">Blockiert</option>
      <option value="completed">Abgeschlossen</option>
    </Select>
    <Select v-if="companies.length > 1" v-model="companyFilter" aria-label="Unternehmen filtern">
      <option value="all">Alle Unternehmen</option>
      <option v-for="company in companies" :key="company" :value="company">{{ company }}</option>
    </Select>
    <Select v-model="sortBy" aria-label="Sortierung">
      <option value="deadline">Frist</option>
      <option value="date">Starttermin</option>
      <option value="percentage">Fortschritt (%)</option>
      <option value="title">Titel (A–Z)</option>
    </Select>
    <Checkbox v-model="own">Meine Kurse</Checkbox>
    <Checkbox v-model="past">Vergangene einschließen</Checkbox>
    <Button
      variant="outline"
      size="sm"
      shape="pill"
      :disabled="!hasExportableRows"
      @click="exportReadinessCsv"
    >
      <Download aria-hidden="true" />
      CSV-Export
    </Button>
  </Card>
  <AsyncState
    v-if="!rows || (needsFallback && fallbackLoading)"
    :state="!rows ? status : 'loading'"
    @retry="reload"
  />
  <template v-else-if="!rows.length && isClient && filteredFallbackRuns.length">
    <p class="text-sm text-muted-foreground tabular-nums" aria-live="polite">
      {{ filteredFallbackRuns.length }} {{ filteredFallbackRuns.length === 1 ? 'Kurs' : 'Kurse' }}
    </p>
    <ul class="grid gap-4 md:grid-cols-2">
      <li v-for="run in filteredFallbackRuns" :key="run.id" class="list-row-virtual min-w-0">
        <article
          :class="
            cn(
              'grid h-full gap-4 rounded-2xl border border-hairline/90 p-5 text-sm shadow-xs',
              accentCardClass(featureAccent(run.id)),
            )
          "
        >
          <div class="flex items-start justify-between gap-2">
            <span
              :class="cn('grid size-10 shrink-0 place-items-center rounded-xl', featureAccent(run.id).chip)"
            >
              <ClipboardCheck class="size-5" aria-hidden="true" />
            </span>
            <Badge :variant="run.archived_at ? 'outline' : run.published ? 'success' : 'secondary'">
              {{ run.archived_at ? 'Archiviert' : run.published ? 'Veröffentlicht' : 'Entwurf' }}
            </Badge>
          </div>
          <div class="grid min-w-0 gap-1 wrap-anywhere">
            <h3 class="font-display text-lg leading-snug font-bold tracking-tight">
              {{ courseTitle(run) }}
            </h3>
            <p v-if="run.organisations?.name" class="text-muted-foreground">{{ run.organisations.name }}</p>
            <p v-if="run.course_sessions[0]" class="inline-flex items-center gap-2 tabular-nums">
              <CalendarDays :class="cn('size-4 shrink-0', featureAccent(run.id).ink)" aria-hidden="true" />
              {{ courseTime(run.course_sessions[0].starts_at, run.time_zone) }}
            </p>
          </div>
          <div class="mt-auto flex flex-wrap gap-2">
            <Button size="sm" variant="accent" shape="pill" as-child>
              <NuxtLink :to="'/readiness/' + run.id">Vorbereitung öffnen</NuxtLink>
            </Button>
            <Button size="sm" variant="outline" shape="pill" as-child>
              <NuxtLink :to="{ path: '/courses', query: { run: run.id } }">
                <ExternalLink class="size-4" aria-hidden="true" />
                Kurs öffnen
              </NuxtLink>
            </Button>
          </div>
        </article>
      </li>
    </ul>
  </template>
  <AsyncState v-else-if="!rows.length" state="empty" />
  <template v-else>
    <p class="text-sm text-muted-foreground tabular-nums" aria-live="polite">
      {{ rows.length }} {{ rows.length === 1 ? 'Kurs' : 'Kurse' }}
    </p>
    <ul class="grid gap-4 md:grid-cols-2">
      <li v-for="row in rows" :key="row.id" class="list-row-virtual min-w-0">
        <NuxtLink
          :to="'/readiness/' + row.id"
          :class="
            cn(
              'group grid h-full gap-4 rounded-2xl border border-hairline/90 p-5 text-sm shadow-xs transition-all duration-200 hover:-translate-y-0.5 hover:shadow-md focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none',
              accentCardClass(featureAccent(row.id)),
            )
          "
        >
          <div class="flex items-start justify-between gap-2">
            <span
              :class="cn('grid size-10 shrink-0 place-items-center rounded-xl', featureAccent(row.id).chip)"
            >
              <ClipboardCheck class="size-5" aria-hidden="true" />
            </span>
            <Badge :variant="statusVariant(row.status)" class="tabular-nums font-semibold">
              {{ progressLabels[row.status] }} · {{ row.percentage }} %
            </Badge>
          </div>
          <div class="grid min-w-0 gap-1 wrap-anywhere">
            <h3 class="font-display text-lg leading-snug font-bold tracking-tight group-hover:text-primary">
              {{ row.title }}
            </h3>
            <p class="text-muted-foreground">{{ row.organisation_name }}</p>
            <p v-if="row.starts_at" class="inline-flex items-center gap-2 tabular-nums">
              <CalendarDays :class="cn('size-4 shrink-0', featureAccent(row.id).ink)" aria-hidden="true" />
              {{ courseTime(row.starts_at, row.time_zone) }}
            </p>
            <p
              v-if="row.preparation_deadline"
              class="inline-flex items-center gap-2 text-muted-foreground tabular-nums"
            >
              <Hourglass :class="cn('size-4 shrink-0', featureAccent(row.id).ink)" aria-hidden="true" />
              Vorbereiten bis {{ courseTime(row.preparation_deadline, row.time_zone) }}
            </p>
          </div>
          <div class="flex items-center gap-4">
            <ProgressRing
              :value="row.percentage"
              :label="row.title + ' Fortschritt'"
              :stroke-class="ringStroke(row.status)"
            />
            <p class="font-medium tabular-nums">
              {{ row.completed_count }} von {{ row.applicable_count }} Schritten erledigt
            </p>
          </div>
          <ul v-if="openChecks(row).length" class="grid gap-1 text-muted-foreground">
            <li
              v-for="check in openChecks(row).slice(0, 3)"
              :key="check.code"
              class="flex items-center gap-2"
            >
              <span aria-hidden="true" class="size-1.5 shrink-0 rounded-full bg-warning" />
              {{ checkLabels[check.code] }} · {{ responsibilities[check.responsible] }}
            </li>
          </ul>
        </NuxtLink>
      </li>
    </ul>
  </template>
</template>
