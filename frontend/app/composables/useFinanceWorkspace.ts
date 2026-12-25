import { useRoute, useRouter, useRuntimeConfig } from '#app'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import { useFinanceEarnings } from '~/composables/finance/useFinanceEarnings'
import { useFinanceHistory } from '~/composables/finance/useFinanceHistory'
import { useFinancePayments } from '~/composables/finance/useFinancePayments'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  financeError,
  financeModes,
  financeOverview,
  type FinanceError,
  type FinanceMode,
  type FinanceOverview,
} from '~/lib/finance'
import { financeRoots, financeSections, financeWorkspaceAccess } from '~/lib/finance-routes'
import { getDateTimeFormatter } from '~/lib/format-cache'
import { jobId } from '~/lib/jobs'
import { sessionRequest } from '~/lib/order-request'
import { readProfile } from '~/lib/profile'
import { validZone } from '../../shared/courses/dates'

function civilTodayIso(zone: string): string {
  const safeZone = validZone(zone) ? zone : 'UTC'
  const parts = getDateTimeFormatter('en-US', {
    timeZone: safeZone,
    calendar: 'iso8601',
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  }).formatToParts(new Date())
  let year = ''
  let month = ''
  let day = ''
  for (const part of parts) {
    if (part.type === 'year') year = part.value
    else if (part.type === 'month') month = part.value
    else if (part.type === 'day') day = part.value
  }
  return year && month && day ? `${year}-${month}-${day}` : new Date().toISOString().slice(0, 10)
}

function initialBrowserZone(): string {
  if (typeof Intl === 'undefined') return 'UTC'
  const candidate = Intl.DateTimeFormat().resolvedOptions().timeZone
  return candidate && validZone(candidate) ? candidate : 'UTC'
}

/** Facade coordinating finance workspace modes, route synchronization, history, earnings, and payments. */
export function useFinanceWorkspace() {
  const rolesForNavigation = shallowRef<string[]>([])
  const route = useRoute()
  const router = useRouter()
  const config = useRuntimeConfig().public
  const installation = useInstallation()
  const lms = computed(() => installation.capabilities.value?.lms === true)
  const client = usePortal()
  const { authenticated, permissions, session } = usePortalAuth()
  const actor = computed(() => (authenticated.value ? session.value?.user.id : undefined))
  const scope = computed(() => JSON.stringify([actor.value, permissions.value]))
  const profileTimeZone = ref(initialBrowserZone())
  const todayIso = computed(() => civilTodayIso(profileTimeZone.value))
  let loadedProfileUserId = ''
  const creatingInvoice = computed(
    () => route.query.invoice === 'new' && route.query.reviewInvoice === undefined,
  )
  const linked = computed(() =>
    route.query.reviewInvoice !== undefined
      ? route.query.reviewInvoice
      : route.query.invoice === 'new'
        ? undefined
        : route.query.invoice,
  )
  const linkedClaim = computed(() => jobId(route.query.claim))
  const hasClaim = computed(() => route.query.claim !== undefined)
  const reviewRequest = computed(() => route.query.reviewRequest)

  const modes = shallowRef<FinanceMode[]>([])
  const mode = ref<FinanceMode>('personal')
  const failure = ref<FinanceError>()
  const historyFailure = ref<FinanceError>()
  const overview = shallowRef<FinanceOverview>()
  const canSubmit = ref(false)
  const series = ref<string>()
  const panel = ref<string>()
  const saved = ref('')
  let directory: AbortController | undefined

  const history = useFinanceHistory({
    client,
    session,
    actor,
    mode,
    modes,
    linked,
    onBeforeLoad: () => {
      historyFailure.value = undefined
      payments.clearPayments()
    },
    onFail: (error) => {
      const kind = financeError(error)
      if (linked.value !== undefined || kind !== 'denied') {
        history.resetHistory()
        payments.clearPayments()
        historyFailure.value = kind
        return
      }
      fail(error)
    },
  })
  const payments = useFinancePayments({
    client,
    session,
    authenticated,
    permissions,
    mode,
    modes,
    invoices: history.invoices,
    onDenied: fail,
    onReceipt: receipt,
  })
  const earnings = useFinanceEarnings({
    client,
    session,
    authenticated,
    route,
    config,
    mode,
    modes,
  })

  function closeSeries() {
    series.value = undefined
    if (route.query.series !== undefined)
      void router.replace({ query: { ...route.query, series: undefined }, hash: route.hash })
  }
  function seriesSaved(message: string) {
    const isLinkedSeries = route.query.series !== undefined
    closeSeries()
    if (isLinkedSeries) saved.value = message
    else receipt(message)
  }
  function closePanel() {
    panel.value = undefined
    if (route.query.invoice === 'new')
      void router.replace({
        query: { ...route.query, invoice: undefined, claim: undefined },
        hash: route.hash,
      })
  }
  function receipt(message: string) {
    const wasNew = route.query.invoice === 'new'
    panel.value = undefined
    saved.value = message
    if (wasNew)
      void router.replace({
        query: { ...route.query, invoice: undefined, claim: undefined },
        hash: route.hash,
      })
    else void refresh(mode.value)
  }
  watch(
    [scope, () => session.value?.user.id],
    ([, userId], [, prevUserId]) => {
      saved.value = ''
      if (userId !== prevUserId) {
        loadedProfileUserId = ''
        profileTimeZone.value = initialBrowserZone()
      }
    },
    { flush: 'sync' },
  )

  function reset() {
    panel.value = undefined
    series.value = undefined
    earnings.resetEarnings()
    canSubmit.value = false
    payments.clearPayments()
    directory?.abort()
    history.resetHistory()
    historyFailure.value = undefined
    overview.value = undefined
    modes.value = []
    failure.value = undefined
  }
  function fail(error: unknown) {
    reset()
    failure.value = financeError(error)
  }
  function loadHistory(append = false) {
    historyFailure.value = undefined
    return history.loadHistory(append)
  }

  async function refresh(requested?: FinanceMode) {
    reset()
    const owner = actor.value
    const ownSession = session.value
    if (!client || !owner || !ownSession) {
      failure.value = 'denied'
      return
    }
    directory = new AbortController()
    const { signal } = directory
    try {
      if (loadedProfileUserId !== owner) {
        void readProfile(client, ownSession, signal)
          .then((profile) => {
            if (signal.aborted || actor.value !== owner) return
            loadedProfileUserId = owner
            if (profile.time_zone && validZone(profile.time_zone)) {
              profileTimeZone.value = profile.time_zone
            }
          })
          .catch(() => {
            // Keep browser time zone fallback if profile read is unavailable.
          })
      }
      const [rawRoles, access] = await Promise.all([
        sessionRequest(client, ownSession, 'session_directory', { p_lookup: 'roles', user: owner }, signal),
        sessionRequest(client, ownSession, 'commercial_access', {}, signal),
      ])
      if (signal.aborted) return
      const roles = z.array(z.string()).parse(rawRoles)
      const allowed = financeModes(roles, access, permissions.value)
      if (
        (!allowed.length && !requested && route.path === '/finance' && route.query.claim === undefined) ||
        (route.path === '/admin/finance' &&
          !allowed.includes('staff') &&
          route.query.reviewInvoice === undefined &&
          route.query.reviewRequest === undefined)
      ) {
        const workspace = financeWorkspaceAccess(roles, permissions.value)
        const target = route.path === '/finance' && workspace.company.accounting ? 'company' : 'staff'
        const section = (['accounting', 'incoming', 'analytics', 'learning'] as const).find(
          (key) => workspace[target][key],
        )
        if (section) {
          await router.replace({
            path: financeRoots[target] + financeSections[section],
            query: route.query,
            hash: route.hash,
          })
          return
        }
      }
      const current = requested ?? allowed[0]
      if (!current || !allowed.includes(current)) {
        failure.value = 'denied'
        return
      }
      canSubmit.value =
        current === 'personal' &&
        typeof access === 'object' &&
        access !== null &&
        'can_submit_invoice' in access &&
        access.can_submit_invoice === true
      rolesForNavigation.value = roles
      modes.value = allowed
      mode.value = current
      if (current === 'staff' && route.query.series !== undefined && linked.value === undefined)
        series.value = jobId(route.query.series)
      void history.loadHistory()
      if (earnings.earningsOpen.value || route.query.claim !== undefined) void earnings.loadEarnings()
      const data = await sessionRequest(
        client,
        ownSession,
        'invoice_history_overview',
        { p_all: current === 'staff' },
        signal,
      )
      if (signal.aborted) return
      overview.value = financeOverview(data)
      if (current === 'personal' && creatingInvoice.value && canSubmit.value) panel.value = 'new'
    } catch (error) {
      if (!signal.aborted) fail(error)
    }
  }
  function openMode(next?: FinanceMode) {
    history.resetFields()
    void refresh(next)
  }
  function switchMode(next: FinanceMode) {
    void router.replace({
      path: next === 'staff' ? '/admin/finance' : '/finance',
      query: {
        ...route.query,
        mode: next,
        series: undefined,
        claim: undefined,
        earnings: undefined,
        invoice: undefined,
        reviewInvoice: undefined,
        reviewRequest: undefined,
      },
    })
  }
  function clearClaim() {
    void router.replace({ query: { ...route.query, claim: undefined, mode: mode.value, earnings: 'all' } })
  }
  watch(
    [
      scope,
      () => session.value?.user.id,
      () => route.path,
      () => route.query.series,
      () => route.query.mode,
      () => route.query.claim,
      () => route.query.earnings,
      () => route.query.invoice,
      () => route.query.reviewInvoice,
      () => route.query.reviewRequest,
    ],
    () => {
      earnings.earningsOpen.value = route.query.claim !== undefined || route.query.earnings === 'all'
      openMode(
        route.path === '/admin/finance' ||
          route.query.reviewInvoice !== undefined ||
          route.query.reviewRequest !== undefined ||
          route.query.series !== undefined
          ? 'staff'
          : route.query.invoice !== undefined
            ? 'personal'
            : route.query.mode === 'staff'
              ? 'staff'
              : route.query.mode === 'personal' || route.query.claim !== undefined
                ? 'personal'
                : undefined,
      )
    },
    { immediate: true, flush: 'sync' },
  )
  onScopeDispose(() => {
    payments.clearPayments()
    earnings.abortEarnings()
    directory?.abort()
    history.abortHistory()
  })

  return {
    rolesForNavigation,
    lms,
    permissions,
    linked,
    linkedClaim,
    hasClaim,
    reviewRequest,
    modes,
    mode,
    failure,
    historyFailure,
    overview,
    todayIso,
    profileTimeZone,
    invoices: history.invoices,
    cursor: history.cursor,
    loading: history.loading,
    fields: history.fields,
    earnings: earnings.earnings,
    earningsOpen: earnings.earningsOpen,
    earningsError: earnings.earningsError,
    earningsLoading: earnings.earningsLoading,
    reconciling: earnings.reconciling,
    reconciliationReport: earnings.reconciliationReport,
    reconciliationLoading: earnings.reconciliationLoading,
    reconciliationError: earnings.reconciliationError,
    confirmationBusy: earnings.confirmationBusy,
    confirmationError: earnings.confirmationError,
    canSubmit,
    series,
    panel,
    saved,
    selectedInvoice: payments.selectedInvoice,
    payments: payments.payments,
    paymentError: payments.paymentError,
    paymentLoading: payments.paymentLoading,
    reversing: payments.reversing,
    reverseError: payments.reverseError,
    closeSeries,
    seriesSaved,
    closePanel,
    closeReconciliation: earnings.closeReconciliation,
    receipt,
    reverse: payments.reverse,
    showPayments: payments.showPayments,
    loadEarnings: earnings.loadEarnings,
    openReconciliation: earnings.openReconciliation,
    loadHistory,
    refresh,
    switchMode,
    clearClaim,
  }
}
