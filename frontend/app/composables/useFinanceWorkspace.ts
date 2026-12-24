import { useRoute, useRouter, useRuntimeConfig } from '#app'
import { computed, onMounted, onScopeDispose, ref, shallowRef, watch } from 'vue'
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
import { jobId } from '~/lib/jobs'
import { sessionRequest } from '~/lib/order-request'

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
  const overview = shallowRef<FinanceOverview>()
  const canSubmit = ref(false)
  const series = ref<string>()
  const panel = ref<string>()
  const saved = ref('')
  let directory: AbortController | undefined
  let checkedAt = 0

  const history = useFinanceHistory({
    client,
    session,
    actor,
    mode,
    modes,
    linked,
    onBeforeLoad: () => payments.clearPayments(),
    onFail: fail,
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
    () => {
      saved.value = ''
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
    overview.value = undefined
    modes.value = []
    failure.value = undefined
  }
  function fail(error: unknown) {
    reset()
    failure.value = financeError(error)
  }

  async function refresh(requested?: FinanceMode) {
    reset()
    checkedAt = Date.now()
    const owner = actor.value
    const ownSession = session.value
    if (!client || !owner || !ownSession) {
      failure.value = 'denied'
      return
    }
    directory = new AbortController()
    const { signal } = directory
    try {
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
  function focus() {
    if (
      !payments.reversing.value &&
      !series.value &&
      !panel.value &&
      !earnings.reconciling.value &&
      !earnings.confirmationBusy.value &&
      actor.value &&
      Date.now() - checkedAt > 30_000
    )
      void refresh(mode.value)
  }
  onMounted(() => window.addEventListener('focus', focus))
  onScopeDispose(() => {
    payments.clearPayments()
    earnings.abortEarnings()
    window.removeEventListener('focus', focus)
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
    overview,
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
    loadHistory: history.loadHistory,
    refresh,
    switchMode,
    clearClaim,
  }
}
