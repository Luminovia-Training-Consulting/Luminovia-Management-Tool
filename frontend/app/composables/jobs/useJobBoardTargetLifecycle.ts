import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { ref, shallowRef } from 'vue'
import { z } from 'zod'
import type { OfferDeliverySummary } from '~/components/organisms/JobOverview.vue'
import { sessionRequest } from '~/lib/order-request'
import { safeRandomUuid } from '~/lib/random-uuid'

const lifecycleVersionSchema = z.object({
  version: z.int().nonnegative(),
  can_duplicate: z.boolean().optional(),
})

const offerDeliverySchema = z
  .object({
    mode: z.string().nullable().optional(),
    locations: z
      .array(z.object({ city: z.string().nullable().optional(), country: z.string().nullable().optional() }))
      .optional(),
  })
  .nullable()

type UseJobBoardTargetLifecycleOptions = {
  getPortal: () => SupabaseClient | null
  getSession: () => Session | null | undefined
  getJobId: () => string | undefined
  canDuplicate: () => boolean
  canArchive: () => boolean
  onClearSaved: () => void
  onDuplicated: (nextId: string) => void
  onArchived: () => void
}

export function useJobBoardTargetLifecycle(options: UseJobBoardTargetLifecycleOptions) {
  const archiveOpen = ref(false)
  const archiving = ref(false)
  const archiveError = ref('')
  const duplicating = ref(false)
  const actionError = ref('')
  const offerDelivery = shallowRef<OfferDeliverySummary | null | undefined>(undefined)
  const offerDeliveryLoading = ref(false)
  const offerDeliveryError = ref(false)

  let deliveryAbort: AbortController | undefined
  let archiveAbort: AbortController | undefined
  let duplicateAbort: AbortController | undefined

  function resetLifecycle() {
    deliveryAbort?.abort()
    archiveAbort?.abort()
    duplicateAbort?.abort()
    deliveryAbort = undefined
    archiveAbort = undefined
    duplicateAbort = undefined
    offerDelivery.value = undefined
    offerDeliveryLoading.value = false
    offerDeliveryError.value = false
    duplicating.value = false
    actionError.value = ''
    archiveOpen.value = false
    archiving.value = false
    archiveError.value = ''
  }

  function clearOfferDelivery() {
    offerDelivery.value = undefined
    offerDeliveryError.value = false
  }

  async function loadOfferDelivery(jobKey: string) {
    const portal = options.getPortal()
    const authSession = options.getSession()
    if (!portal || !authSession || offerDeliveryLoading.value) return
    deliveryAbort?.abort()
    const controller = new AbortController()
    deliveryAbort = controller
    offerDeliveryLoading.value = true
    offerDeliveryError.value = false
    try {
      const raw = await sessionRequest(
        portal,
        authSession,
        'training_offer_delivery',
        { p_job_id: jobKey },
        controller.signal,
      )
      if (controller.signal.aborted) return
      offerDelivery.value = offerDeliverySchema.parse(raw)
    } catch {
      if (!controller.signal.aborted) offerDeliveryError.value = true
    } finally {
      if (deliveryAbort === controller) {
        deliveryAbort = undefined
        offerDeliveryLoading.value = false
      }
    }
  }

  async function duplicateCurrentJob() {
    const portal = options.getPortal()
    const authSession = options.getSession()
    const jobId = options.getJobId()
    if (!portal || !authSession || !jobId || !options.canDuplicate() || duplicating.value) return
    duplicateAbort?.abort()
    const controller = new AbortController()
    duplicateAbort = controller
    duplicating.value = true
    options.onClearSaved()
    actionError.value = ''
    try {
      const rawLifecycle = await sessionRequest(
        portal,
        authSession,
        'job_lifecycle',
        { p_job_id: jobId },
        controller.signal,
      )
      const lifecycle = lifecycleVersionSchema.parse(rawLifecycle)
      if (lifecycle.can_duplicate === false) {
        actionError.value = 'Dieser Auftrag kann derzeit nicht dupliziert werden.'
        return
      }
      const receipt = await sessionRequest(
        portal,
        authSession,
        'manage_job_offer',
        {
          p_job_id: jobId,
          p_expected_version: lifecycle.version,
          p_action: 'duplicate',
          p_payload: {},
          p_request_id: safeRandomUuid(),
        },
        controller.signal,
      )
      const nextId = z.uuid().parse(receipt)
      if (nextId === jobId) throw new Error('duplicate_conflict')
      if (controller.signal.aborted) return
      options.onDuplicated(nextId)
    } catch {
      if (!controller.signal.aborted) actionError.value = 'Auftrag konnte nicht dupliziert werden.'
    } finally {
      if (duplicateAbort === controller) {
        duplicateAbort = undefined
        duplicating.value = false
      }
    }
  }

  async function confirmArchive() {
    const portal = options.getPortal()
    const authSession = options.getSession()
    const jobId = options.getJobId()
    if (!portal || !authSession || !jobId || !options.canArchive() || archiving.value) return
    archiveAbort?.abort()
    const controller = new AbortController()
    archiveAbort = controller
    archiving.value = true
    archiveError.value = ''
    try {
      const rawLifecycle = await sessionRequest(
        portal,
        authSession,
        'job_lifecycle',
        { p_job_id: jobId },
        controller.signal,
      )
      const lifecycle = lifecycleVersionSchema.parse(rawLifecycle)
      const receipt = await sessionRequest(
        portal,
        authSession,
        'manage_job_offer',
        {
          p_job_id: jobId,
          p_expected_version: lifecycle.version,
          p_action: 'archived',
          p_payload: {},
          p_request_id: safeRandomUuid(),
        },
        controller.signal,
      )
      if (receipt !== jobId) throw new Error('archive_conflict')
      if (controller.signal.aborted) return
      archiveOpen.value = false
      options.onArchived()
    } catch {
      if (!controller.signal.aborted) {
        archiveError.value = 'Auftrag konnte nicht archiviert werden. Bitte Stand neu laden.'
      }
    } finally {
      if (archiveAbort === controller) {
        archiveAbort = undefined
        archiving.value = false
      }
    }
  }

  return {
    archiveOpen,
    archiving,
    archiveError,
    duplicating,
    actionError,
    offerDelivery,
    offerDeliveryLoading,
    offerDeliveryError,
    resetLifecycle,
    clearOfferDelivery,
    loadOfferDelivery,
    duplicateCurrentJob,
    confirmArchive,
  }
}
