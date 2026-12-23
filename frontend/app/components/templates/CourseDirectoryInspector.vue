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
import type { RunPlan } from '~/lib/template-removal'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseInspectorActions from '~/components/organisms/CourseInspectorActions.vue'
const CourseWorkspace = defineAsyncComponent(() => import('~/components/templates/CourseWorkspace.vue'))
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
  cancel: []
  confirm: []
  review: []
}>()

const portal = usePortal()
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
  emit('loaded', undefined)
  price.value = undefined
  showPrices.value = false
  detailState.value = 'loading'
  const requested = props.selected
  if (!portal || !props.actor || !requested) {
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
    const args = courseRequest(props.actor, requested, true)
    const coursePromise = portal.rpc('course_library', args).abortSignal(signal)
    const accessPromise = props.manageOrders ? portal.rpc('commission_access').abortSignal(signal) : undefined
    const [{ data, error }, access] = await Promise.all([coursePromise, accessPromise])
    if (signal.aborted) return
    if (error) throw error
    const result = courseDetail(data, requested)
    if (!result) {
      detailState.value = 'empty'
      return
    }
    course.value = result
    emit('loaded', result)
    if (props.manageOrders && result.jobs.some((job) => !job.company_internal) && access && !access.error) {
      showPrices.value = priceAccess.safeParse(access.data).data?.can_manage_gross === true
    }
  } catch (error) {
    if (!signal.aborted) detailState.value = courseFailure(error)
  }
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

watch([() => props.actor, () => props.selected, () => props.manageOrders, () => props.refreshTick], inspect, {
  immediate: true,
})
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
      @reload="inspect"
    />
    <AsyncState
      v-else
      :state="detailState"
      :message="detailState === 'empty' ? 'Dieser Kurs ist nicht verfügbar.' : undefined"
      @retry="inspect"
    />
  </Dialog>
</template>
