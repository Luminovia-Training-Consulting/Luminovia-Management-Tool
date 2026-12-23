<script setup lang="ts">
import { computed, onScopeDispose, provide, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import {
  courseFailure,
  coursePage,
  coursePageSize,
  courseRequest,
  courseFacetOptions,
  filterCourses,
  indexCourse,
  sortCourses,
  type CourseEntry,
  type CourseFailure,
  type CourseSortKey,
  type CourseSummary,
} from '~/lib/course-library'
import { deCollator } from '~/lib/format-cache'
import { cachedRead, invalidateQueryCache } from '~/lib/query-cache'
import {
  courseCardReadinessLimit,
  courseCardReadinessListSchema,
  type CourseCardReadiness,
} from '~/lib/course-readiness'
import CourseDirectoryCard from '~/components/organisms/CourseDirectoryCard.vue'

type ServerFacets = {
  lecturers: { id: string; display_name: string }[]
  companies: { id: string; name: string }[]
}

const serverFacetsSchema = z.object({
  lecturers: z.array(z.object({ id: z.uuid(), display_name: z.string() })).max(500),
  companies: z.array(z.object({ id: z.uuid(), name: z.string() })).max(500),
})

const readinessKey = Symbol.for('luminovia.courseReadinessMap')

const props = defineProps<{
  actor?: string
  selected: string
  canPlan: boolean
  refreshTick: number
}>()

defineEmits<{
  refresh: []
  select: [id: string]
}>()

const portal = usePortal()
const search = ref('')
const debouncedSearch = ref('')
const entries = shallowRef<CourseEntry[]>([])
const serverFacets = shallowRef<ServerFacets>()
const readinessByRun = shallowRef<ReadonlyMap<string, CourseCardReadiness>>(new Map())
provide(readinessKey, readinessByRun)
const status = ref('all')
const offer = ref('all')
const lecturer = ref('all')
const company = ref('all')
const phase = ref('all')
const mine = ref(false)
const sort = ref<CourseSortKey>('date')
const baseComplete = ref(false)
const serverFilterActive = ref(false)

function uniqueIdByLabel<T extends { id: string }>(rows: readonly T[], label: (row: T) => string) {
  const counts = new Map<string, number>()
  const first = new Map<string, string>()
  for (const row of rows) {
    const key = label(row)
    counts.set(key, (counts.get(key) ?? 0) + 1)
    if (!first.has(key)) first.set(key, row.id)
  }
  const unique = new Map<string, string>()
  for (const [key, count] of counts) {
    const id = first.get(key)
    if (count === 1 && id) unique.set(key, id)
  }
  return unique
}

const lecturerIds = computed(() =>
  serverFacets.value
    ? uniqueIdByLabel(serverFacets.value.lecturers, (row) => row.display_name)
    : new Map<string, string>(),
)
const companyIds = computed(() =>
  serverFacets.value
    ? uniqueIdByLabel(serverFacets.value.companies, (row) => row.name)
    : new Map<string, string>(),
)
const selectedLecturerId = computed(() =>
  lecturer.value === 'all' ? null : (lecturerIds.value.get(lecturer.value) ?? null),
)
const selectedCompanyId = computed(() =>
  company.value === 'all' ? null : (companyIds.value.get(company.value) ?? null),
)
const filtered = computed(() =>
  sortCourses(
    filterCourses(entries.value, search.value, status.value, offer.value, Date.now(), {
      lecturer: lecturer.value,
      company: company.value,
      phase: phase.value,
      mine: mine.value ? props.actor : undefined,
    }),
    sort.value,
  ),
)
const facets = computed(() => {
  if (!serverFacets.value) return courseFacetOptions(entries.value)
  return {
    lecturers: [...new Set(serverFacets.value.lecturers.map((row) => row.display_name))].sort(
      deCollator.compare,
    ),
    companies: [...new Set(serverFacets.value.companies.map((row) => row.name))].sort(deCollator.compare),
  }
})
const loading = ref(false)
const more = ref(false)
const failure = ref<CourseFailure>()
let listRequest: AbortController | undefined
let facetsRequest: AbortController | undefined
let readinessRequest: AbortController | undefined
let searchTimer: ReturnType<typeof setTimeout> | undefined
let lastFilterKey = JSON.stringify([null, null, ''])

function currentFilterKey() {
  return JSON.stringify([selectedCompanyId.value, selectedLecturerId.value, debouncedSearch.value])
}

async function loadFacets(force = false) {
  facetsRequest?.abort()
  if (!portal || !props.actor) {
    serverFacets.value = undefined
    return
  }
  const actor = props.actor
  const controller = new AbortController()
  facetsRequest = controller
  try {
    const parsed = await cachedRead(
      { userId: actor, key: 'course-facets', ttlMs: 45_000, force, signal: controller.signal },
      async (signal) => {
        const { data, error } = await portal
          .rpc('course_library', { p_lookup: 'facets', internal: false, own: false })
          .abortSignal(signal)
        if (error) throw error
        const result = serverFacetsSchema.safeParse(data)
        if (!result.success) throw new Error('invalid_facets')
        return result.data
      },
    )
    if (!controller.signal.aborted && facetsRequest === controller) serverFacets.value = parsed
  } catch {
    // Gracefully fall back to loaded-page facets if backend or mock does not stub facets.
  }
}

async function loadReadiness(pageRows: CourseSummary[]) {
  if (!portal || !props.actor) return
  const actor = props.actor
  const missing = pageRows
    .filter((row) => !row.archived_at && !readinessByRun.value.has(row.id))
    .map((row) => row.id)
  if (!missing.length) return
  readinessRequest ??= new AbortController()
  const controller = readinessRequest
  const { signal } = controller
  const chunks: string[][] = []
  for (let i = 0; i < missing.length; i += courseCardReadinessLimit) {
    chunks.push(missing.slice(i, i + courseCardReadinessLimit))
  }
  const batches = await Promise.all(
    chunks.map(async (chunk) => {
      try {
        const key = 'course-readiness-batch:' + [...chunk].sort().join(',')
        return await cachedRead({ userId: actor, key, ttlMs: 30_000, signal }, async (sharedSignal) => {
          const { data, error } = await portal
            .rpc('course_card_readiness', { p_course_run_ids: chunk })
            .abortSignal(sharedSignal)
          if (error) throw error
          const parsed = courseCardReadinessListSchema.safeParse(data)
          if (!parsed.success) throw new Error('invalid_readiness')
          return parsed.data
        })
      } catch {
        return []
      }
    }),
  )
  if (signal.aborted || readinessRequest !== controller) return
  const items = batches.flat()
  if (!items.length) return
  const next = new Map(readinessByRun.value)
  for (const item of items) next.set(item.id, item)
  readinessByRun.value = next
}

async function load(append = false) {
  listRequest?.abort()
  listRequest = new AbortController()
  const { signal } = listRequest
  failure.value = undefined
  if (!portal || !props.actor) {
    entries.value = []
    more.value = false
    baseComplete.value = false
    serverFilterActive.value = false
    loading.value = false
    failure.value = 'denied'
    return
  }
  loading.value = true
  const cursor = append ? entries.value.at(-1)?.row : undefined
  const hasServerFilter = Boolean(
    selectedCompanyId.value || selectedLecturerId.value || debouncedSearch.value,
  )
  const args: Record<string, unknown> = {
    ...courseRequest(props.actor, cursor, true),
    company: selectedCompanyId.value,
    ...(selectedLecturerId.value ? { lecturer: selectedLecturerId.value } : {}),
    ...(debouncedSearch.value ? { search: debouncedSearch.value } : {}),
  }
  try {
    const { data, error } = await portal.rpc('course_library', args).abortSignal(signal)
    if (signal.aborted) return
    if (error) throw error
    const page = coursePage(data, cursor)
    const previous = new Set(append ? entries.value.map((entry) => entry.row.id) : [])
    if (page.some((row) => previous.has(row.id))) throw new Error('COURSE_DUPLICATE')
    const mapped = page.map(indexCourse)
    entries.value = append ? [...entries.value, ...mapped] : mapped
    more.value = page.length === coursePageSize
    if (!append) {
      if (!hasServerFilter) {
        serverFilterActive.value = false
        baseComplete.value = page.length < coursePageSize
      } else {
        serverFilterActive.value = true
        baseComplete.value = false
      }
    } else if (!serverFilterActive.value && page.length < coursePageSize) {
      baseComplete.value = true
    }
    lastFilterKey = currentFilterKey()
    void loadReadiness(page)
  } catch (error) {
    if (!signal.aborted) {
      failure.value = courseFailure(error)
      if (failure.value === 'denied') {
        entries.value = []
        baseComplete.value = false
        serverFilterActive.value = false
      }
    }
  } finally {
    if (!signal.aborted) loading.value = false
  }
}

watch(search, (term) => {
  if (searchTimer) clearTimeout(searchTimer)
  const normalized = term.trim()
  if (!normalized) {
    debouncedSearch.value = ''
    return
  }
  searchTimer = setTimeout(() => {
    debouncedSearch.value = normalized
  }, 250)
})

watch([selectedCompanyId, selectedLecturerId, debouncedSearch], () => {
  if (!props.actor) return
  if (currentFilterKey() === lastFilterKey) return
  if (baseComplete.value && !serverFilterActive.value) return
  void load(false)
})

watch(
  () => props.actor,
  () => {
    if (searchTimer) clearTimeout(searchTimer)
    readinessRequest?.abort()
    readinessRequest = undefined
    readinessByRun.value = new Map()
    serverFacets.value = undefined
    entries.value = []
    more.value = false
    baseComplete.value = false
    serverFilterActive.value = false
    search.value = ''
    debouncedSearch.value = ''
    status.value = 'all'
    offer.value = 'all'
    lecturer.value = company.value = phase.value = 'all'
    mine.value = false
    lastFilterKey = JSON.stringify([null, null, ''])
    void loadFacets()
    void load()
  },
  { immediate: true },
)
watch(
  () => props.refreshTick,
  () => {
    readinessRequest?.abort()
    readinessRequest = undefined
    readinessByRun.value = new Map()
    baseComplete.value = false
    serverFilterActive.value = false
    invalidateQueryCache('course-')
    void loadFacets(true)
    void load()
  },
)
onScopeDispose(() => {
  if (searchTimer) clearTimeout(searchTimer)
  listRequest?.abort()
  facetsRequest?.abort()
  readinessRequest?.abort()
})

const rows = computed<CourseSummary[]>(() => entries.value.map((entry) => entry.row))
</script>

<template>
  <CourseDirectoryCard
    v-model:search="search"
    v-model:status="status"
    v-model:offer="offer"
    v-model:lecturer="lecturer"
    v-model:company="company"
    v-model:phase="phase"
    v-model:mine="mine"
    v-model:sort="sort"
    :lecturers="facets.lecturers"
    :companies="facets.companies"
    :can-filter-mine="!!actor"
    :total="entries.length"
    :filtered="filtered"
    :selected="selected"
    :loading="loading"
    :more="more"
    :failure="failure"
    :can-plan="canPlan"
    @refresh="$emit('refresh')"
    @select="$emit('select', $event)"
    @retry="load(more)"
    @load-more="load(true)"
  >
    <template #removal>
      <slot name="removal" />
    </template>
    <template #actions>
      <slot name="actions" :rows="rows" />
    </template>
    <template #export>
      <slot name="export" :rows="rows" />
    </template>
  </CourseDirectoryCard>
</template>
