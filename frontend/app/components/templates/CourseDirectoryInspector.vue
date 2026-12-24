<script setup lang="ts">
import { defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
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
import { cachedRead, invalidateQueryCache } from '~/lib/query-cache'
import type { RunPlan } from '~/lib/template-removal'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseInspectorActions from '~/components/organisms/CourseInspectorActions.vue'
const CourseWorkspace = defineAsyncComponent(() => import('~/components/templates/CourseWorkspace.vue'))
const CourseAdminEditDialog = defineAsyncComponent(
  () => import('~/components/templates/CourseAdminEditDialog.vue'),
)
import Dialog from '~/components/ui/Dialog.vue'

const props = defineProps<{
  actor?: string
  selected: string
  manageOrders: boolean
  canPlan: boolean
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

const portal = usePortal()
const course = shallowRef<CourseDetail>()
const detailState = ref<CourseFailure | 'loading' | 'empty'>('loading')
const showPrices = ref(false)
const price = shallowRef<PriceView>()
const adminEditOpen = ref(false)
let detailRequest: AbortController | undefined
let priceRequest: AbortController | undefined
let lastRefreshTick = props.refreshTick
let lastActor = props.actor
let lastSelected = props.selected
let lastManageOrders = props.manageOrders

async function inspect(force = false) {
  detailRequest?.abort()
  priceRequest?.abort()
  const requested = props.selected
  const actor = props.actor
  const keepCurrent = force && Boolean(course.value && course.value.id === requested)
  if (!keepCurrent) {
    course.value = undefined
    emit('loaded', undefined)
    price.value = undefined
    showPrices.value = false
    detailState.value = 'loading'
  }
  if (!portal || !actor || !requested) {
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
  detailRequest = new AbortController()
  const { signal } = detailRequest
  try {
    const args = courseRequest(actor, requested, true)
    const coursePromise = cachedRead(
      { userId: actor, key: `course-detail:${requested}`, ttlMs: 25_000, force, signal },
      async (sharedSignal) => {
        const { data, error } = await portal.rpc('course_library', args).abortSignal(sharedSignal)
        if (error) throw error
        return data
      },
    )
    const accessPromise = props.manageOrders ? portal.rpc('commission_access').abortSignal(signal) : undefined
    const [data, access] = await Promise.all([coursePromise, accessPromise])
    if (signal.aborted) return
    const result = courseDetail(data, requested)
    if (!result) {
      detailState.value = 'empty'
      course.value = undefined
      emit('loaded', undefined)
      return
    }
    course.value = result
    emit('loaded', result)
    if (props.manageOrders && result.jobs.some((job) => !job.company_internal) && access && !access.error) {
      showPrices.value = priceAccess.safeParse(access.data).data?.can_manage_gross === true
    }
  } catch (error) {
    if (!signal.aborted && !keepCurrent) detailState.value = courseFailure(error)
  }
}

function reloadFresh() {
  invalidateQueryCache(`course-detail:${props.selected}`)
  invalidateQueryCache('course-job-fee:')
  invalidateQueryCache('course-own-fees:')
  invalidateQueryCache('course-commission:')
  invalidateQueryCache('agenda')
  void inspect(true)
}

function onAdminSaved() {
  invalidateQueryCache('course-')
  invalidateQueryCache('course-job-fee:')
  invalidateQueryCache('course-own-fees:')
  invalidateQueryCache('course-commission:')
  invalidateQueryCache('agenda')
  emit('refresh')
}

function openLinkedScheduleFromAdmin(run: CourseDetail) {
  adminEditOpen.value = false
  emit('edit', run)
}

async function togglePrice(job: string) {
  if (
    !portal ||
    !props.actor ||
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
    const data = await cachedRead(
      { userId: props.actor, key: `course-commission:${job}`, ttlMs: 30_000, signal },
      async (sharedSignal) => {
        const { data, error } = await portal
          .rpc('job_commission_report', { p_job_id: job })
          .order('claim_id')
          .abortSignal(sharedSignal)
        if (error) throw error
        return data
      },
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
    if (targetChanged) adminEditOpen.value = false
    void inspect(force)
  },
  { immediate: true },
)
onScopeDispose(() => {
  detailRequest?.abort()
  priceRequest?.abort()
})
</script>

<template>
  <Dialog
    v-model:open="open"
    class="max-h-[92dvh] w-[min(72rem,calc(100%-2rem))]"
    :title="course ? courseTitle(course) : 'Kursdetails'"
    :description="course?.organisations?.name"
  >
    <div class="flex flex-col gap-5">
      <CourseInspectorActions
        v-model:acknowledged="acknowledged"
        v-model:confirmation="confirmation"
        :course="course"
        :can-plan="canPlan"
        :manage-orders="manageOrders"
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
        @cancel="$emit('cancel')"
        @confirm="$emit('confirm')"
        @review="$emit('review')"
      />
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
        :message="detailState === 'empty' ? 'Dieser Kurs ist nicht verfügbar.' : undefined"
        @retry="reloadFresh"
      />
    </div>
  </Dialog>
  <CourseAdminEditDialog
    v-if="adminEditOpen && course"
    v-model:open="adminEditOpen"
    :course="course"
    @saved="onAdminSaved"
    @edit-linked-schedule="openLinkedScheduleFromAdmin"
  />
</template>
