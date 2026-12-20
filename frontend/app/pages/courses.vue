<script setup lang="ts">
import { useRoute, useRouter } from '#app'
import { RefreshCw } from 'lucide-vue-next'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseRow from '~/components/molecules/CourseRow.vue'
import CourseOverview from '~/components/organisms/CourseOverview.vue'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  courseDetail,
  courseFailure,
  coursePage,
  coursePageSize,
  courseRequest,
  courseTitle,
  filterCourses,
  indexCourse,
  orderPrices,
  priceAccess,
  type CourseDetail,
  type CourseEntry,
  type CourseFailure,
  type PriceView,
} from '~/lib/course-library'

const portal = usePortal()
const { session, permissions, authenticated } = usePortalAuth()
const route = useRoute()
const router = useRouter()
const actor = computed(() => (authenticated.value ? session.value?.user.id : undefined))
const manageOrders = computed(() =>
  ['courses.manage', 'jobs.manage'].every((p) => permissions.value.includes(p)),
)
const selected = computed(() => (typeof route.query.run === 'string' ? route.query.run.toLowerCase() : ''))
const inspectorOpen = computed({
  get: () => !!selected.value,
  set(open) {
    if (!open) {
      const query = { ...route.query }
      delete query.run
      if (query.view === 'course') delete query.view
      void router.replace({ query })
    }
  },
})
function select(id: string) {
  void router.replace({ query: { ...route.query, run: id, view: 'course' } })
}

const search = ref('')
const entries = shallowRef<CourseEntry[]>([])
const filtered = computed(() => filterCourses(entries.value, search.value))
const loading = ref(false)
const more = ref(false)
const failure = ref<CourseFailure>()
let listRequest: AbortController | undefined

async function load(append = false) {
  listRequest?.abort()
  listRequest = new AbortController()
  const { signal } = listRequest
  failure.value = undefined
  if (!append) {
    entries.value = []
    more.value = false
  }
  if (!portal || !actor.value) {
    loading.value = false
    failure.value = 'denied'
    return
  }
  loading.value = true
  const cursor = entries.value.at(-1)?.row
  try {
    const { data, error } = await portal
      .rpc('course_library', courseRequest(actor.value, cursor))
      .abortSignal(signal)
    if (signal.aborted) return
    if (error) throw error
    const page = coursePage(data, cursor)
    const previous = new Set(entries.value.map((entry) => entry.row.id))
    if (page.some((row) => previous.has(row.id))) throw new Error('COURSE_DUPLICATE')
    entries.value = [...entries.value, ...page.map(indexCourse)]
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

const course = shallowRef<CourseDetail>()
const detailState = ref<CourseFailure | 'loading' | 'empty'>('loading')
const showPrices = ref(false)
const price = shallowRef<PriceView>()
let detailRequest: AbortController | undefined
let priceRequest: AbortController | undefined
async function inspect() {
  detailRequest?.abort()
  priceRequest?.abort()
  course.value = undefined
  price.value = undefined
  showPrices.value = false
  detailState.value = 'loading'
  const requested = selected.value
  if (!portal || !actor.value || !requested) return
  if (!z.uuid().safeParse(requested).success) {
    detailState.value = 'empty'
    return
  }
  detailRequest = new AbortController()
  const { signal } = detailRequest
  try {
    const args = courseRequest(actor.value, requested, manageOrders.value)
    const { data, error } = await portal.rpc('course_library', args).abortSignal(signal)
    if (signal.aborted) return
    if (error) throw error
    const result = courseDetail(data, requested)
    if (!result) {
      detailState.value = 'empty'
      return
    }
    course.value = result
    if (!manageOrders.value || !result.jobs.some((job) => !job.company_internal)) return
    const access = await portal.rpc('commission_access').abortSignal(signal)
    if (!signal.aborted && !access.error)
      showPrices.value = priceAccess.safeParse(access.data).data?.can_manage_gross === true
  } catch (error) {
    if (!signal.aborted) detailState.value = courseFailure(error)
  }
}

async function togglePrice(job: string) {
  if (
    !portal ||
    !actor.value ||
    !showPrices.value ||
    !course.value?.jobs.some((row) => row.id === job && !row.company_internal)
  )
    return
  priceRequest?.abort()
  if (price.value?.job === job && price.value.state !== 'unavailable') {
    price.value = undefined
    return
  }
  priceRequest = new AbortController()
  const { signal } = priceRequest
  price.value = { job, state: 'loading', rows: [] }
  try {
    const { data, error } = await portal
      .rpc('job_commission_report', { p_job_id: job })
      .order('claim_id')
      .abortSignal(signal)
    if (signal.aborted) return
    if (error) throw error
    price.value = { job, state: 'ready', rows: orderPrices(data, job) }
  } catch (error) {
    if (!signal.aborted) price.value = { job, state: courseFailure(error), rows: [] }
  }
}

watch(
  actor,
  () => {
    search.value = ''
    void load()
  },
  { immediate: true },
)
watch([actor, selected, manageOrders], inspect, { immediate: true })
onScopeDispose(() => {
  listRequest?.abort()
  detailRequest?.abort()
  priceRequest?.abort()
})
function refreshCourse() {
  void load()
  void inspect()
}
</script>

<template>
  <div
    class="flex items-start gap-5 xl:[&>aside]:sticky xl:[&>aside]:top-4 xl:[&>aside]:max-h-[calc(100dvh-2rem)] xl:[&>aside]:overflow-y-auto"
  >
    <Card class="min-w-0 flex-1 gap-0 overflow-hidden p-0">
      <header class="space-y-4 border-b p-4">
        <div class="flex items-center justify-between gap-3">
          <div>
            <h2 class="text-lg font-semibold">Kursübersicht</h2>
            <p class="text-xs text-muted-foreground" aria-live="polite">
              {{ filtered.length }} von {{ entries.length }} geladenen Kursen
            </p>
          </div>
          <Button
            size="icon"
            variant="ghost"
            aria-label="Kurse aktualisieren"
            :disabled="loading"
            @click="refreshCourse"
          >
            <RefreshCw aria-hidden="true" />
          </Button>
        </div>
        <SearchField
          v-model="search"
          label="Geladene Kurse durchsuchen"
          placeholder="Kurs, Firma, Ort oder Auftrag suchen"
        />
      </header>
      <ul v-if="filtered.length" class="divide-y">
        <li v-for="entry in filtered" :key="entry.row.id">
          <CourseRow :entry="entry" :active="entry.row.id === selected" @select="select" />
        </li>
      </ul>
      <AsyncState v-if="failure" :state="failure" @retry="load(more)" />
      <AsyncState v-else-if="loading" state="loading" />
      <AsyncState
        v-else-if="!filtered.length"
        state="empty"
        :message="search ? 'Kein Treffer in den geladenen Kursen.' : 'Keine Kurse verfügbar.'"
      />
      <footer v-if="more && !loading && !failure" class="flex justify-center border-t p-3">
        <Button variant="outline" @click="load(true)">Weitere Kurse laden</Button>
      </footer>
    </Card>
    <DetailInspector
      v-model:open="inspectorOpen"
      :title="course ? courseTitle(course) : 'Kursdetails'"
      :description="course?.organisations?.name"
    >
      <CourseOverview
        v-if="course"
        :course="course"
        :show-prices="showPrices"
        :price="price"
        @price-request="togglePrice"
      />
      <AsyncState
        v-else
        :state="detailState"
        :message="detailState === 'empty' ? 'Dieser Kurs ist nicht verfügbar.' : undefined"
        @retry="inspect"
      />
    </DetailInspector>
  </div>
</template>
