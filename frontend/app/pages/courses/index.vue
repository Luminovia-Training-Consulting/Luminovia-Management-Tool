<script setup lang="ts">
import CourseCreator from '~/components/templates/CourseCreator.vue'
import CourseArchive from '~/components/templates/CourseArchive.vue'
import { useRoute, useRouter } from '#app'
import { RefreshCw } from 'lucide-vue-next'
import { computed, onScopeDispose, reactive, ref, shallowRef, watch } from 'vue'
import { useCourseRemoval } from '~/composables/useCourseRemoval'
import TemplateReview from '~/components/organisms/TemplateReview.vue'
import { z } from 'zod'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseRow from '~/components/molecules/CourseRow.vue'
import CourseWorkspace from '~/components/templates/CourseWorkspace.vue'
import CoursePlanner from '~/components/templates/CoursePlanner.vue'
import CourseLinkedSchedule from '~/components/templates/CourseLinkedSchedule.vue'
import { mayPlan } from '~/lib/course-planning'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useInstallation } from '~/composables/useInstallation'
import { readProfileRoles } from '~/lib/profile'
import {
  courseDetail,
  courseFailure,
  coursePage,
  coursePageSize,
  courseRequest,
  courseTitle,
  filterCourses,
  offerFilters,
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
const { capabilities, state: installationState, refresh: refreshInstallation } = useInstallation()
const directory = ref<'pending' | 'learning' | 'courses' | 'denied'>('pending')
watch(
  [() => session.value?.access_token, () => capabilities.value?.academy, () => permissions.value.join(',')],
  (_, __, cleanup) => {
    const controller = new AbortController()
    cleanup(() => controller.abort())
    directory.value = 'pending'
    if (!capabilities.value || !portal || !session.value) return
    if (capabilities.value.academy) {
      directory.value = 'learning'
      return
    }
    if (permissions.value.includes('courses.manage') || !capabilities.value.lms) {
      directory.value = 'courses'
      return
    }
    void readProfileRoles(portal, session.value, controller.signal)
      .then((roles) => {
        if (!controller.signal.aborted)
          directory.value =
            roles.includes('participant') && roles.every((role) => role === 'participant' || role === 'guest')
              ? 'learning'
              : 'courses'
      })
      .catch(() => {
        if (!controller.signal.aborted) directory.value = 'courses'
      })
  },
  { immediate: true, flush: 'sync' },
)
const actor = computed(() =>
  authenticated.value && directory.value === 'courses' ? session.value?.user.id : undefined,
)
const manageOrders = computed(() =>
  ['courses.manage', 'jobs.manage'].every((p) => permissions.value.includes(p)),
)
const selected = computed(() => (typeof route.query.run === 'string' ? route.query.run.toLowerCase() : ''))
watch(
  [directory, selected],
  () => {
    if (directory.value === 'learning')
      void router.replace({
        path: '/lms',
        query: {
          run: selected.value || undefined,
          creator: capabilities.value?.academy ? route.query.creator : undefined,
          startCreator: capabilities.value?.academy ? route.query.startCreator : undefined,
          section: route.query.section === 'materials' ? 'materials' : undefined,
        },
      })
  },
  { immediate: true },
)
const planning = shallowRef<{ mode: 'single' | 'series'; run?: CourseDetail }>()
const canPlan = computed(() => !!actor.value && mayPlan(permissions.value))
watch([actor, selected, canPlan], () => {
  planning.value = undefined
})
const inspectorOpen = computed({
  get: () => !!selected.value && !planning.value,
  set(open) {
    if (!open) {
      const query = { ...route.query }
      delete query.run
      delete query.section
      if (query.view === 'course') delete query.view
      void router.replace({ query })
    }
  },
})
function select(id: string) {
  void router.replace({ query: { ...route.query, run: id, view: 'course', section: undefined } })
}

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
const removal = reactive(
  useCourseRemoval(canPlan, course, (id) => {
    if (selected.value === id) inspectorOpen.value = false
    void load()
  }),
)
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
  if (!portal || !actor.value || !requested) {
    detailState.value = 'denied'
    return
  }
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
    status.value = 'all'
    offer.value = 'all'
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
function saved(ids: string[]) {
  planning.value = undefined
  void load()
  if (ids[0] === selected.value) void inspect()
  else if (ids[0]) select(ids[0])
}
</script>

<template>
  <AsyncState
    v-if="directory !== 'courses'"
    :state="installationState === 'ready' ? 'loading' : installationState"
    @retry="refreshInstallation"
  />
  <div
    v-else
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
        <p v-if="removal.notice" role="status" class="text-sm text-success">{{ removal.notice }}</p>
        <p v-if="removal.failure" role="alert" class="text-sm text-danger">{{ removal.failure }}</p>
        <Button v-if="removal.failure && !removal.pending" variant="outline" @click="removal.retry++"
          >Löschzugriff erneut prüfen</Button
        >
        <p v-if="removal.saving" role="status">Löschvorgang wird geprüft …</p>
        <Button v-else-if="removal.attempt" variant="outline" @click="removal.execute()"
          >Unbestätigten Löschvorgang erneut prüfen</Button
        >
        <div v-for="op in removal.pending" :key="op.operation_id" class="grid gap-2 text-sm">
          <p class="wrap-anywhere">
            {{ op.status === 'failed' ? 'Löschung fehlgeschlagen' : 'Löschung ausstehend' }} · {{ op.id }}
          </p>
          <Button
            variant="outline"
            :disabled="removal.saving || !!removal.attempt"
            @click="removal.execute(op)"
            >Löschvorgang fortsetzen</Button
          >
        </div>
        <div v-if="canPlan" class="flex flex-wrap gap-2">
          <Button @click="planning = { mode: 'single' }">Durchführung planen</Button>
          <Button variant="outline" @click="planning = { mode: 'series' }">Kursserie planen</Button>
          <CourseCreator v-if="capabilities" :flags="capabilities" @created="refreshCourse" />
          <CourseArchive :rows="entries.map((entry) => entry.row)" @changed="refreshCourse" />
          <Button variant="outline" as-child
            ><NuxtLink to="/courses/exchange">JSON-Import / Export</NuxtLink></Button
          >
        </div>
        <div class="grid gap-2 sm:grid-cols-2 xl:grid-cols-[minmax(0,1fr)_auto_auto]">
          <SearchField
            class="sm:col-span-2 xl:col-span-1"
            v-model="search"
            label="Geladene Kurse durchsuchen"
            placeholder="Kurs, Firma, Ort oder Auftrag suchen"
          />
          <Select v-model="status" aria-label="Kursstatus">
            <option value="all">Alle Status</option>
            <option value="published">Veröffentlicht</option>
            <option value="draft">Entwurf</option>
            <option value="archived">Archiviert</option>
          </Select>
          <Select v-model="offer" aria-label="Auftragsstatus">
            <option value="all">Alle Aufträge</option>
            <option v-for="(label, key) in offerFilters" :key="key" :value="key">{{ label }}</option>
          </Select>
        </div>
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
        :message="
          search || status !== 'all' || offer !== 'all'
            ? 'Kein Treffer in den geladenen Kursen.'
            : 'Keine Kurse verfügbar.'
        "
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
      <p v-if="removal.failure" role="alert" class="text-sm text-danger xl:hidden">{{ removal.failure }}</p>
      <p v-if="removal.saving" role="status" class="text-sm xl:hidden">Löschvorgang wird geprüft …</p>
      <TemplateReview
        v-if="removal.reviewing"
        run
        v-model:acknowledged="removal.ack"
        v-model:confirmation="removal.confirmation"
        :linked="[]"
        :busy="removal.checking"
        :plan="removal.plan"
        :failure="removal.previewError"
        @cancel="removal.cancel"
        @confirm="removal.confirm"
        @retry="removal.review"
      />
      <Button
        v-else-if="canPlan && course?.template_id && !course.jobs.length"
        :disabled="removal.saving || !!removal.attempt || removal.pending?.some((op) => op.id === selected)"
        variant="outline"
        @click="planning = { mode: 'single', run: course }"
        >Durchführung bearbeiten</Button
      >
      <Button
        v-else-if="
          manageOrders &&
          course &&
          !course.archived_at &&
          course.jobs.length === 1 &&
          course.jobs[0]?.status !== 'archived'
        "
        variant="outline"
        :disabled="removal.saving || !!removal.attempt || removal.pending?.some((op) => op.id === selected)"
        @click="planning = { mode: 'single', run: course }"
        >Kurstermine ändern</Button
      >
      <p v-else-if="canPlan && course?.jobs.length" class="text-sm text-muted-foreground">
        Änderungen an verknüpften Durchführungen erfordern eine Prüfung der Aufträge.
      </p>
      <Button
        v-if="removal.allowed && !removal.reviewing"
        variant="outline"
        class="text-danger"
        @click="removal.review"
        >Durchführung löschen</Button
      >
      <CourseWorkspace
        v-if="course"
        :key="course.id"
        :course="course"
        :manage-orders="manageOrders"
        :show-prices="showPrices"
        :price="price"
        @price-request="togglePrice"
        @reload="inspect"
      />
      <AsyncState
        v-else
        :state="detailState"
        :message="detailState === 'empty' ? 'Dieser Kurs ist nicht verfügbar.' : undefined"
        @retry="inspect"
      />
    </DetailInspector>
    <CourseLinkedSchedule
      v-if="canPlan && planning?.run?.jobs.length"
      :run="planning.run"
      @close="planning = undefined"
      @saved="saved"
    />
    <CoursePlanner
      v-else-if="canPlan && planning"
      v-bind="planning"
      @close="planning = undefined"
      @saved="saved"
    />
  </div>
</template>
