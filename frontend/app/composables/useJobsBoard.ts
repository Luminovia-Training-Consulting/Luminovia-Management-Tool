import { useRoute, useRouter } from '#app'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { acceptOffer, claimConsent, claimMessages, inspectOffer, type ClaimCheck } from '~/lib/job-claim'
import type { SavedJobView } from '~/lib/job-management'
import { invalidateDomainQueries } from '~/lib/query-client'
import { safeRandomUuid } from '~/lib/random-uuid'
import {
  defaultJobFilters,
  discoverJobs,
  discoveryFilters,
  jobError,
  jobId,
  readJob,
  type JobCard,
  type JobCursor,
  type JobDetail,
  type JobError,
  type JobFilters,
} from '~/lib/jobs'

export function useJobsBoard() {
  const client = usePortal()
  const { authenticated, session, permissions } = usePortalAuth()
  const route = useRoute()
  const router = useRouter()
  const actor = computed(() => (authenticated.value ? session.value?.user.id : undefined))
  const scope = computed(() => JSON.stringify([actor.value, permissions.value]))
  const selected = computed(() => jobId(route.query.job))
  const inspectorOpen = computed(() => route.query.job !== undefined)
  const { roles: sessionRoles, loaded: sessionRolesLoaded } = useSessionRoles(() => inspectorOpen.value)
  const search = ref('')
  const query = ref('')
  const history = ref(false)
  const filters = ref<JobFilters>({ ...defaultJobFilters })
  let applied: JobFilters = { ...defaultJobFilters }
  const { capabilities } = useInstallation()

  const invalidRange = computed(() => {
    try {
      discoveryFilters(search.value, history.value, filters.value)
      return false
    } catch {
      return true
    }
  })

  const items = shallowRef<JobCard[]>([])
  const cursor = shallowRef<JobCursor | null>(null)
  const loading = ref(false)
  const refreshing = ref(false)
  const failure = ref<JobError>()
  let lastScopeKey = ''
  let request: AbortController | undefined

  function select(id?: string) {
    void router.replace({ query: { ...route.query, job: id } })
  }

  async function load(append = false) {
    if (!append && invalidRange.value) return
    if (append && (!cursor.value || loading.value)) return
    request?.abort()
    request = new AbortController()
    const { signal } = request
    const sameScope = lastScopeKey === scope.value
    lastScopeKey = scope.value
    const keepStale = !append && sameScope && items.value.length > 0
    if (!append) {
      if (!keepStale) {
        items.value = []
        cursor.value = null
      }
      query.value = search.value.trim()
      applied = { ...filters.value }
    }
    failure.value = undefined
    if (keepStale) {
      refreshing.value = true
      loading.value = false
    } else {
      loading.value = true
      refreshing.value = false
    }
    try {
      if (!client || !actor.value || !session.value) {
        items.value = []
        cursor.value = null
        failure.value = 'denied'
        return
      }
      const existing = keepStale ? [] : items.value
      const page = await discoverJobs(
        client,
        session.value,
        query.value,
        history.value,
        keepStale ? null : cursor.value,
        existing,
        signal,
        applied,
      )
      if (signal.aborted) return
      items.value = keepStale ? page.items : [...items.value, ...page.items]
      cursor.value = page.next_cursor
    } catch (error) {
      if (signal.aborted) return
      failure.value = jobError(error)
      if (!keepStale || failure.value === 'denied') {
        cursor.value = null
      }
      if (failure.value === 'denied') items.value = []
    } finally {
      if (!signal.aborted) {
        loading.value = false
        refreshing.value = false
      }
    }
  }

  function restore(view: SavedJobView) {
    const { q, include_history, ...fields } = view.filters
    filters.value = fields
    history.value = include_history
    search.value = q
    void load()
  }

  // Exact dispatch access can be granted even when discovery isn't available.
  const detail = shallowRef<JobDetail>()
  const detailError = ref<JobError>()
  const refresh = ref(0)
  const review = shallowRef<ClaimCheck>()
  const reviewError = ref<JobError>()
  const agreed = ref(false)
  const busy = ref(false)
  const notice = ref('')
  let attempt: { key: string; consent: string } | undefined
  let current: AbortSignal | undefined

  function reload() {
    void load()
    refresh.value++
  }
  function staffingChanged(id: string) {
    invalidateDomainQueries('agenda', 'orders:', 'dashboard', 'cq:', 'course-')
    if (id !== selected.value) select(id)
    reload()
  }
  function released() {
    invalidateDomainQueries('agenda', 'orders:', 'dashboard', 'cq:', 'course-')
    notice.value = 'Krankmeldung erfasst. Die freigegebenen Termine stehen als Vertretung bereit.'
    reload()
  }
  function resetFilters(skipLoad = false) {
    filters.value = { ...defaultJobFilters }
    search.value = ''
    history.value = false
    if (skipLoad) {
      if (lastScopeKey !== scope.value) {
        items.value = []
        cursor.value = null
        failure.value = undefined
      }
      return
    }
    void load()
  }
  function toggleHistory() {
    history.value = !history.value
    void load()
  }

  watch(
    [scope, actor],
    () => {
      resetFilters(inspectorOpen.value)
    },
    { immediate: true, flush: 'sync' },
  )
  watch(inspectorOpen, (open) => {
    if (!open && lastScopeKey !== scope.value && !loading.value && !refreshing.value) {
      void load()
    }
  })
  onScopeDispose(() => request?.abort())

  async function accept() {
    const job = detail.value
    const owner = session.value
    const signal = current
    if (
      !owner ||
      !client ||
      !job ||
      !signal ||
      signal.aborted ||
      !actor.value ||
      busy.value ||
      !agreed.value ||
      review.value?.state !== 'ready'
    )
      return
    const consent = claimConsent(job, owner.user.id)
    if (attempt?.consent !== consent) attempt = { key: safeRandomUuid(), consent }
    busy.value = true
    try {
      const result = await acceptOffer(
        {
          client,
          session: owner,
          permissions: permissions.value,
          signal,
          roles: sessionRolesLoaded.value ? sessionRoles.value : undefined,
        },
        job,
        consent,
        attempt.key,
      )
      if (signal.aborted) return
      notice.value = claimMessages[result]
      agreed.value = false
      if (result === 'confirmed' || result === 'already_assigned') {
        attempt = undefined
        invalidateDomainQueries('agenda', 'orders:', 'dashboard', 'cq:', 'course-')
        void load()
        refresh.value++
      } else review.value = { state: result === 'conflict' ? 'conflict' : 'closed' }
    } catch {
      if (!signal.aborted)
        notice.value = 'Annahme nicht bestätigt. Prüfe den Status oder wiederhole die Anfrage.'
    } finally {
      if (!signal.aborted) busy.value = false
    }
  }

  watch(
    [scope, selected],
    () => {
      notice.value = ''
      attempt = undefined
    },
    { flush: 'sync' },
  )
  watch(
    [scope, selected, refresh, actor],
    async ([scopeKey, id, , actorId], prev, cleanup) => {
      const isRefreshOnly =
        prev !== undefined &&
        prev[0] === scopeKey &&
        prev[1] === id &&
        prev[3] === actorId &&
        Boolean(detail.value && detail.value.id === id)
      if (!isRefreshOnly) {
        detail.value = undefined
        review.value = undefined
        agreed.value = false
      }
      reviewError.value = undefined
      busy.value = false
      detailError.value = undefined
      if (!id || !client || !actor.value || !session.value) {
        detail.value = undefined
        review.value = undefined
        detailError.value = 'denied'
        return
      }
      const controller = new AbortController()
      cleanup(() => controller.abort())
      try {
        const owner = session.value
        current = controller.signal
        const result = await readJob(client, owner, id, controller.signal, isRefreshOnly)
        if (controller.signal.aborted) return
        detail.value = result
        if (result.dispatch_only) return
        try {
          const checked = await inspectOffer(
            {
              client,
              session: owner,
              signal: controller.signal,
              permissions: permissions.value,
              roles: sessionRolesLoaded.value ? sessionRoles.value : undefined,
            },
            result,
          )
          if (!controller.signal.aborted) review.value = checked
        } catch (error) {
          if (!controller.signal.aborted) reviewError.value = jobError(error)
        }
      } catch (error) {
        if (!controller.signal.aborted) {
          const mapped = jobError(error)
          if (mapped === 'denied' || !isRefreshOnly) detail.value = undefined
          detailError.value = mapped
        }
      }
    },
    { immediate: true, flush: 'sync' },
  )

  return {
    permissions,
    capabilities,
    sessionRoles,
    sessionRolesLoaded,
    selected,
    inspectorOpen,
    search,
    history,
    filters,
    invalidRange,
    items,
    cursor,
    loading,
    refreshing,
    failure,
    detail,
    detailError,
    refresh,
    review,
    reviewError,
    agreed,
    busy,
    notice,
    select,
    load,
    restore,
    reload,
    staffingChanged,
    released,
    resetFilters,
    toggleHistory,
    accept,
  }
}
