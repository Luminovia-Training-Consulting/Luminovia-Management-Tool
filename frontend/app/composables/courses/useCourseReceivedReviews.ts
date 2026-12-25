import { computed, onScopeDispose, ref, shallowRef, watch, type Ref } from 'vue'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { deCollator } from '~/lib/format-cache'
import { scopedRpc } from '~/lib/scoped-rpc'
import { downloadTable } from '~/lib/table-transfer'

export type ReceivedReviewFilter = 'all' | 'visible' | 'hidden'
export type ReceivedReviewSort = 'date_desc' | 'date_asc' | 'title_asc' | 'rating_desc' | 'rating_asc'

const receivedReviewSchema = z.object({
  id: z.string(),
  course_run_id: z.string().nullable(),
  course_title: z.string().nullable(),
  rating: z.number().int().min(1).max(5),
  comment: z.string().nullable(),
  version: z.number().int(),
  created_at: z.string().nullable(),
  updated_at: z.string().nullable(),
  mine: z.boolean(),
  reviewer_label: z.string(),
  reviewer_id: z.string().nullable(),
  hidden: z.boolean(),
  moderation_reason: z.string().nullable(),
})
export type ReceivedReview = z.infer<typeof receivedReviewSchema>

export function useCourseReceivedReviews(activeTab: Ref<string>, hasLecturerRole: Ref<boolean>) {
  const client = usePortal()
  const { session, permissions } = usePortalAuth()

  const received = shallowRef<ReceivedReview[]>()
  const receivedLoading = ref(false)
  const receivedExporting = ref(false)
  const receivedError = ref<'denied' | 'unavailable'>()
  const receivedSearch = ref('')
  const receivedFilter = ref<ReceivedReviewFilter>('all')
  const receivedSort = ref<ReceivedReviewSort>('date_desc')
  let receivedController: AbortController | undefined
  let exportController: AbortController | undefined

  async function loadReceived() {
    const actor = session.value
    if (!client || !actor || !hasLecturerRole.value) return
    receivedController?.abort()
    const ctrl = new AbortController()
    receivedController = ctrl
    receivedLoading.value = true
    receivedError.value = undefined
    try {
      const raw = await scopedRpc(
        { client, session: actor, permissions: permissions.value, signal: ctrl.signal },
        'lecturer_reviews',
        { p_user_id: actor.user.id },
      )
      if (ctrl.signal.aborted) return
      received.value = receivedReviewSchema.array().parse(raw)
    } catch (cause) {
      if (!ctrl.signal.aborted) {
        const code = cause && typeof cause === 'object' && 'code' in cause ? String(cause.code) : ''
        receivedError.value = code === '42501' ? 'denied' : 'unavailable'
      }
    } finally {
      if (receivedController === ctrl) receivedController = undefined
      if (!ctrl.signal.aborted) receivedLoading.value = false
    }
  }

  watch(
    [activeTab, hasLecturerRole, () => session.value?.user.id ?? ''],
    ([tab, isLecturer, userId], prev) => {
      if (prev && prev[2] !== userId) {
        receivedController?.abort()
        exportController?.abort()
        received.value = undefined
        receivedError.value = undefined
      }
      if (
        tab === 'received' &&
        isLecturer &&
        userId &&
        received.value === undefined &&
        !receivedLoading.value
      ) {
        void loadReceived()
      }
    },
    { immediate: true },
  )

  onScopeDispose(() => {
    receivedController?.abort()
    exportController?.abort()
  })

  const filteredReceived = computed(() => {
    const term = receivedSearch.value.trim().toLocaleLowerCase('de')
    const matched = (received.value ?? []).filter((item) => {
      if (receivedFilter.value === 'visible' && item.hidden) return false
      if (receivedFilter.value === 'hidden' && !item.hidden) return false
      if (!term) return true
      return [item.course_title ?? '', item.comment ?? '', item.reviewer_label, item.moderation_reason ?? '']
        .join(' ')
        .toLocaleLowerCase('de')
        .includes(term)
    })
    return [...matched].sort((a, b) => {
      switch (receivedSort.value) {
        case 'date_asc':
          return (a.created_at ?? '').localeCompare(b.created_at ?? '')
        case 'title_asc':
          return deCollator.compare(a.course_title ?? '', b.course_title ?? '')
        case 'rating_desc':
          return b.rating - a.rating
        case 'rating_asc':
          return a.rating - b.rating
        default:
          return (b.created_at ?? '').localeCompare(a.created_at ?? '')
      }
    })
  })

  async function exportReceivedCsv() {
    const actor = session.value
    if (!client || !actor || !filteredReceived.value.length || receivedExporting.value) return
    exportController?.abort()
    const ctrl = new AbortController()
    exportController = ctrl
    receivedExporting.value = true
    try {
      await downloadTable(
        { client, session: actor, permissions: permissions.value, signal: ctrl.signal },
        'luminovia-erhaltene-bewertungen',
        ['Kurs', 'Datum', 'Bewertung', 'Status', 'Moderationsgrund', 'Kommentar', 'Bewertende Person'],
        'csv',
        filteredReceived.value.map((item) => [
          item.course_title ?? '',
          item.created_at ?? '',
          String(item.rating),
          item.hidden ? 'Ausgeblendet' : 'Sichtbar',
          item.moderation_reason ?? '',
          item.comment ?? '',
          item.reviewer_label,
        ]),
      )
    } catch {
      if (!ctrl.signal.aborted) receivedError.value = 'unavailable'
    } finally {
      if (exportController === ctrl) exportController = undefined
      if (!ctrl.signal.aborted) receivedExporting.value = false
    }
  }

  return {
    received,
    receivedLoading,
    receivedExporting,
    receivedError,
    receivedSearch,
    receivedFilter,
    receivedSort,
    filteredReceived,
    loadReceived,
    exportReceivedCsv,
  }
}
