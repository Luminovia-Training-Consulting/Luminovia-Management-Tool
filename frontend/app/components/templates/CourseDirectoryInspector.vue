<script setup lang="ts">
import { useRouter } from '#app'
import { defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  courseDetail,
  courseFailure,
  courseRequest,
  courseTitle,
  orderPrices,
  priceAccess,
  type CourseDetail,
  type CourseFailure,
  type PriceView,
} from '~/lib/course-library'
import { sessionRequest } from '~/lib/order-request'
import { fetchPortalQuery, invalidateDomainQueries } from '~/lib/query-client'
import type { RunPlan } from '~/lib/template-removal'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseInspectorActions from '~/components/organisms/CourseInspectorActions.vue'
const CourseWorkspace = defineAsyncComponent(() => import('~/components/templates/CourseWorkspace.vue'))
const CourseAdminEditDialog = defineAsyncComponent(
  () => import('~/components/templates/CourseAdminEditDialog.vue'),
)
const CourseReuseDialog = defineAsyncComponent(() => import('~/components/templates/CourseReuseDialog.vue'))

const props = defineProps<{
  actor?: string
  selected: string
  manageOrders: boolean
  canPlan: boolean
  canRemove?: boolean
  deleteLoading?: boolean
  editRequestTick?: number
  refreshTick: number
  reviewing: boolean
  allowed: boolean
  saving: boolean
  duplicating?: boolean
  checking: boolean
  hasAttempt: boolean
  hasPendingSelected: boolean
  plan?: RunPlan
  failure: string
  previewError: string
}>()

const open = defineModel<boolean>('open', { required: true })
const acknowledged = defineModel<boolean>('acknowledged', { required: true })
const confirmation = defineModel<string>('confirmation', { required: true })

const emit = defineEmits<{
  loaded: [course: CourseDetail | undefined]
  edit: [run: CourseDetail]
  duplicate: [run: CourseDetail]
  refresh: []
  cancel: []
  confirm: []
  review: []
}>()

const router = useRouter()
const portal = usePortal()
const { session } = usePortalAuth()
const course = shallowRef<CourseDetail>()
const detailState = ref<CourseFailure | 'loading' | 'empty'>('loading')
const showPrices = ref(false)
const price = shallowRef<PriceView>()
const adminEditOpen = ref(false)
const reuseOpen = ref(false)
let detailRequest: AbortController | undefined
let accessRequest: AbortController | undefined
let priceRequest: AbortController | undefined
let lastRefreshTick = props.refreshTick
let lastEditRequestTick = props.editRequestTick ?? 0
let lastActor = props.actor
let lastSelected = props.selected
let lastManageOrders = props.manageOrders

function startCommissionAccess(actor: string):
  | {
      controller: AbortController
      promise: Promise<boolean>
    }
  | undefined {
  const currentSession = session.value
  if (!portal || !currentSession || !props.manageOrders) return undefined
  const controller = new AbortController()
  accessRequest = controller
  const promise = fetchPortalQuery(
    { userId: actor, key: 'commission-access', ttlMs: 60_000, signal: controller.signal },
    async (sharedSignal) => {
      const activeSession = session.value
      if (!activeSession) return false
      const data = await sessionRequest(portal, activeSession, 'commission_access', {}, sharedSignal)
      return priceAccess.safeParse(data).data?.can_manage_gross === true
    },
  ).catch(() => false)
  return { controller, promise }
}

async function inspect(force = false) {
  detailRequest?.abort()
  accessRequest?.abort()
  priceRequest?.abort()
  const requested = props.selected
  const actor = props.actor
  const currentSession = session.value
  const keepCurrent = force && Boolean(course.value && course.value.id === requested)
  if (!keepCurrent) {
    course.value = undefined
    emit('loaded', undefined)
    price.value = undefined
    showPrices.value = false
    detailState.value = 'loading'
  }
  if (!portal || !actor || !currentSession || !requested) {
    detailState.value = 'denied'
    course.value = undefined
    emit('loaded', undefined)
    return
  }
  if (!z.uuid().safeParse(requested).success) {
    detailState.value = 'empty'
    course.value = undefined
    emit('loaded', undefined)
    return
  }
  const controller = new AbortController()
  detailRequest = controller
  const { signal } = controller
  // Start commission_access concurrently so detail rendering and price-capability resolution do not waterfall.
  const accessTask = startCommissionAccess(actor)
  try {
    const args = courseRequest(actor, requested, true)
    const data = await fetchPortalQuery(
      { userId: actor, key: `course-detail:${requested}`, ttlMs: 25_000, force, signal },
      (sharedSignal) => sessionRequest(portal, currentSession, 'course_library', args, sharedSignal),
    )
    if (signal.aborted) {
      accessTask?.controller.abort()
      return
    }
    const result = courseDetail(data, requested)
    if (!result) {
      accessTask?.controller.abort()
      detailState.value = 'empty'
      course.value = undefined
      emit('loaded', undefined)
      return
    }
    course.value = result
    emit('loaded', result)
    if (accessTask && result.jobs.some((j) => !j.company_internal)) {
      void accessTask.promise.then((allowed) => {
        if (!accessTask.controller.signal.aborted && course.value?.id === result.id) {
          showPrices.value = allowed
        }
      })
    } else {
      accessTask?.controller.abort()
    }
  } catch (error) {
    accessTask?.controller.abort()
    if (!signal.aborted && !keepCurrent) detailState.value = courseFailure(error)
  }
}

function reloadFresh() {
  invalidateDomainQueries(
    `course-detail:${props.selected}`,
    'course-list:',
    'course-facets',
    'course-readiness-batch:',
    'course-job-detail:',
    'course-job-fee:',
    'course-own-fees:',
    'course-commission:',
    'agenda',
    'orders:',
    'dashboard',
  )
  emit('refresh')
}

function onAdminSaved() {
  invalidateDomainQueries(
    `course-detail:${props.selected}`,
    'course-list:',
    'course-facets',
    'course-readiness-batch:',
    'course-job-detail:',
    'course-job-fee:',
    'course-own-fees:',
    'course-commission:',
    'agenda',
    'orders:',
    'dashboard',
  )
  emit('refresh')
}

function openLinkedScheduleFromAdmin(run: CourseDetail) {
  adminEditOpen.value = false
  emit('edit', run)
}

function onReused(courseRunId: string) {
  reuseOpen.value = false
  invalidateDomainQueries(
    'course-list:',
    'course-facets',
    'course-readiness-batch:',
    'agenda',
    'orders:',
    'dashboard',
  )
  emit('refresh')
  void router.push({ query: { run: courseRunId } })
}

async function togglePrice(job: string) {
  const currentSession = session.value
  if (
    !portal ||
    !props.actor ||
    !currentSession ||
    !showPrices.value ||
    !course.value?.jobs.some((row) => row.id === job && !row.company_internal)
  )
    return
  priceRequest?.abort()
  if (price.value?.job === job && price.value.state !== 'unavailable') {
    price.value = undefined
    return
  }
  const controller = new AbortController()
  priceRequest = controller
  const { signal } = controller
  price.value = { job, state: 'loading', rows: [] }
  try {
    const data = await fetchPortalQuery(
      { userId: props.actor, key: `course-commission:${job}`, ttlMs: 30_000, signal },
      (sharedSignal) =>
        sessionRequest(portal, currentSession, 'job_commission_report', { p_job_id: job }, sharedSignal),
    )
    if (signal.aborted) return
    price.value = { job, state: 'ready', rows: orderPrices(data, job) }
  } catch (error) {
    if (!signal.aborted) price.value = { job, state: courseFailure(error), rows: [] }
  }
}

watch(
  [() => props.actor, () => props.selected, () => props.manageOrders, () => props.refreshTick],
  ([actor, selected, manageOrders, tick]) => {
    const targetChanged =
      actor !== lastActor || selected !== lastSelected || manageOrders !== lastManageOrders
    const force = tick !== lastRefreshTick
    lastActor = actor
    lastSelected = selected
    lastManageOrders = manageOrders
    lastRefreshTick = tick
    if (targetChanged) {
      adminEditOpen.value = false
      reuseOpen.value = false
    }
    void inspect(force)
  },
  { immediate: true },
)
watch(
  () => props.editRequestTick ?? 0,
  (tick) => {
    if (tick === lastEditRequestTick) return
    lastEditRequestTick = tick
    if (course.value && props.canPlan) adminEditOpen.value = true
  },
)
watch(open, (isOpen) => {
  if (!isOpen) {
    detailRequest?.abort()
    accessRequest?.abort()
    priceRequest?.abort()
  }
})
onScopeDispose(() => {
  detailRequest?.abort()
  accessRequest?.abort()
  priceRequest?.abort()
})
</script>

<template>
  <UModal
    v-model:open="open"
    :title="course ? courseTitle(course) : 'Kursdetails'"
    :description="course?.organisations?.name"
    :ui="{
      content: 'max-h-[92dvh] w-[min(72rem,calc(100%-2rem))] max-w-none',
      body: 'min-h-0 flex-1 overflow-y-auto p-5',
    }"
  >
    <template #body>
      <div class="flex flex-col gap-5">
        <CourseInspectorActions
          v-model:acknowledged="acknowledged"
          v-model:confirmation="confirmation"
          :course="course"
          :can-plan="canPlan"
          :manage-orders="manageOrders"
          :can-remove="canRemove"
          :delete-loading="deleteLoading"
          :reviewing="reviewing"
          :allowed="allowed"
          :saving="saving"
          :duplicating="duplicating"
          :checking="checking"
          :has-attempt="hasAttempt"
          :has-pending-selected="hasPendingSelected"
          :plan="plan"
          :failure="failure"
          :preview-error="previewError"
          @edit="$emit('edit', $event)"
          @admin-edit="adminEditOpen = true"
          @duplicate="$emit('duplicate', $event)"
          @open-templates="
            (run) => void router.push({ path: '/templates', query: { search: courseTitle(run) } })
          "
          @cancel="$emit('cancel')"
          @confirm="$emit('confirm')"
          @review="$emit('review')"
        />
        <div v-if="canPlan && course && !reviewing" class="flex justify-end">
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-copy-plus"
            class="rounded-full"
            :disabled="saving || hasAttempt || hasPendingSelected"
            @click="reuseOpen = true"
          >
            Kurskopie planen
          </UButton>
        </div>
        <CourseWorkspace
          v-if="course"
          :key="course.id"
          :course="course"
          :manage-orders="manageOrders"
          :show-prices="showPrices"
          :price="price"
          @price-request="togglePrice"
          @reload="reloadFresh"
        />
        <AsyncState
          v-else
          :state="detailState"
          variant="detail"
          :message="detailState === 'empty' ? 'Dieser Kurs ist nicht verfügbar.' : undefined"
          @retry="reloadFresh"
        />
      </div>
    </template>
  </UModal>
  <CourseAdminEditDialog
    v-if="adminEditOpen && course"
    v-model:open="adminEditOpen"
    :course="course"
    @saved="onAdminSaved"
    @edit-linked-schedule="openLinkedScheduleFromAdmin"
  />
  <CourseReuseDialog
    v-if="reuseOpen && course"
    v-model:open="reuseOpen"
    :course="course"
    @created="onReused"
  />
</template>
