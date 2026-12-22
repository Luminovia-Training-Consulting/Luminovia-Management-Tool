<script setup lang="ts">
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { usePortal } from '~/composables/usePortal'
import {
  courseFailure,
  coursePage,
  coursePageSize,
  courseRequest,
  filterCourses,
  indexCourse,
  type CourseEntry,
  type CourseFailure,
  type CourseSummary,
} from '~/lib/course-library'
import CourseDirectoryCard from '~/components/organisms/CourseDirectoryCard.vue'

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
const entries = shallowRef<CourseEntry[]>([])
const status = ref('all')
const offer = ref('all')
const filtered = computed(() => filterCourses(entries.value, search.value, status.value, offer.value))
const loading = ref(false)
const more = ref(false)
const failure = ref<CourseFailure>()
let listRequest: AbortController | undefined

async function load(append = false) {
  listRequest?.abort()
  listRequest = new AbortController()
  const { signal } = listRequest
  failure.value = undefined
  if (!portal || !props.actor) {
    entries.value = []
    more.value = false
    loading.value = false
    failure.value = 'denied'
    return
  }
  loading.value = true
  const cursor = append ? entries.value.at(-1)?.row : undefined
  try {
    const { data, error } = await portal
      .rpc('course_library', courseRequest(props.actor, cursor))
      .abortSignal(signal)
    if (signal.aborted) return
    if (error) throw error
    const page = coursePage(data, cursor)
    const previous = new Set(append ? entries.value.map((entry) => entry.row.id) : [])
    if (page.some((row) => previous.has(row.id))) throw new Error('COURSE_DUPLICATE')
    const mapped = page.map(indexCourse)
    entries.value = append ? [...entries.value, ...mapped] : mapped
    more.value = page.length === coursePageSize
  } catch (error) {
    if (!signal.aborted) {
      failure.value = courseFailure(error)
      if (failure.value === 'denied') entries.value = []
    }
  } finally {
    if (!signal.aborted) loading.value = false
  }
}

watch(
  () => props.actor,
  () => {
    entries.value = []
    more.value = false
    search.value = ''
    status.value = 'all'
    offer.value = 'all'
    void load()
  },
  { immediate: true },
)
watch(
  () => props.refreshTick,
  () => {
    void load()
  },
)
onScopeDispose(() => {
  listRequest?.abort()
})

const rows = computed<CourseSummary[]>(() => entries.value.map((entry) => entry.row))
</script>

<template>
  <CourseDirectoryCard
    v-model:search="search"
    v-model:status="status"
    v-model:offer="offer"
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
      <slot name="export" />
    </template>
  </CourseDirectoryCard>
</template>
