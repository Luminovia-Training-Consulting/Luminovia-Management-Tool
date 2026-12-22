import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { ref, shallowRef, type ComputedRef, type Ref } from 'vue'
import type { RouteLocationNormalizedLoaded } from 'vue-router'
import { downloadCourseDocument } from '~/lib/document-download'
import { financeError, type FinanceError, type FinanceMode } from '~/lib/finance'
import { reconciliation } from '~/lib/finance-assignment'
import { earningRequest, parseEarnings, type Earning } from '~/lib/finance-details'
import { sessionRequest } from '~/lib/order-request'

export interface FinanceEarningsDeps {
  client: SupabaseClient | null
  session: Ref<Session | null>
  authenticated: ComputedRef<boolean>
  route: RouteLocationNormalizedLoaded
  config: { supabaseUrl: string; supabasePublishableKey: string }
  mode: Ref<FinanceMode>
  modes: Ref<FinanceMode[]>
}

/** Manages lecturer earnings snapshot, staff reconciliation report, and confirmation PDF downloads. */
export function useFinanceEarnings(deps: FinanceEarningsDeps) {
  const earnings = shallowRef<Earning[]>([])
  const earningsOpen = ref(false)
  const earningsError = ref<FinanceError>()
  const earningsLoading = ref(false)
  let earningController: AbortController | undefined

  const reconciling = shallowRef<Earning>()
  const reconciliationReport = shallowRef<Awaited<ReturnType<typeof reconciliation>>>()
  const reconciliationLoading = ref(false)
  const reconciliationError = ref<FinanceError>()
  const confirmationBusy = ref(false)
  const confirmationError = ref('')
  let reconciliationController: AbortController | undefined
  let confirmationController: AbortController | undefined

  function closeReconciliation() {
    reconciliationController?.abort()
    reconciling.value = undefined
    reconciliationReport.value = undefined
    reconciliationError.value = undefined
    reconciliationLoading.value = false
  }

  function resetEarnings() {
    closeReconciliation()
    confirmationController?.abort()
    confirmationBusy.value = false
    confirmationError.value = ''
    earningController?.abort()
    earnings.value = []
  }

  function abortEarnings() {
    earningController?.abort()
    reconciliationController?.abort()
    confirmationController?.abort()
  }

  async function loadEarnings() {
    const owner = deps.session.value
    if (!owner || !deps.client || !deps.modes.value.includes(deps.mode.value)) return
    const claim = deps.route.query.claim
    const current = deps.mode.value
    earningController?.abort()
    earningController = new AbortController()
    const { signal } = earningController
    earningsOpen.value = true
    earnings.value = []
    earningsError.value = undefined
    earningsLoading.value = true
    try {
      const req = earningRequest(current, claim)
      const data = await sessionRequest(
        deps.client,
        owner,
        'finance_earnings_snapshot',
        { p_all: req.p_all, p_claim_id: req.p_claim_id ?? null },
        signal,
      )
      if (!signal.aborted) earnings.value = parseEarnings(data, owner.user.id, current, claim)
    } catch (error) {
      if (!signal.aborted) earningsError.value = financeError(error)
    } finally {
      if (!signal.aborted) earningsLoading.value = false
    }
  }

  async function openReconciliation(row: Earning) {
    const owner = deps.session.value
    if (!owner || !deps.client || !deps.authenticated.value || !deps.modes.value.includes(deps.mode.value))
      return
    if (deps.mode.value === 'staff') {
      reconciliationController?.abort()
      reconciliationController = new AbortController()
      const { signal } = reconciliationController
      reconciling.value = row
      reconciliationReport.value = undefined
      reconciliationError.value = undefined
      reconciliationLoading.value = true
      try {
        const report = await reconciliation(
          (method, ...args) =>
            sessionRequest(
              deps.client!,
              owner,
              method,
              (args[0] ?? {}) as import('~/lib/order-request').SessionRpcArgs<typeof method>,
              signal,
            ),
          row.claim_id,
        )
        if (!signal.aborted) reconciliationReport.value = report
      } catch (error) {
        if (!signal.aborted) reconciliationError.value = financeError(error)
      } finally {
        if (!signal.aborted) reconciliationLoading.value = false
      }
      return
    }
    confirmationController?.abort()
    confirmationController = new AbortController()
    const { signal } = confirmationController
    confirmationBusy.value = true
    confirmationError.value = ''
    try {
      const locale =
        typeof navigator !== 'undefined' && navigator.language.toLowerCase().startsWith('en') ? 'en' : 'de'
      await downloadCourseDocument({
        client: deps.client,
        session: owner,
        config: deps.config,
        signal,
        name:
          locale === 'de' ? 'luminovia-auftragsbestaetigung.pdf' : 'luminovia-assignment-confirmation.pdf',
        courseDocument: { kind: 'assignment_confirmation', id: row.claim_id, locale },
      })
    } catch {
      if (!signal.aborted) confirmationError.value = 'Die Auftragsbestätigung ist nicht verfügbar.'
    } finally {
      if (!signal.aborted) confirmationBusy.value = false
    }
  }

  return {
    earnings,
    earningsOpen,
    earningsError,
    earningsLoading,
    reconciling,
    reconciliationReport,
    reconciliationLoading,
    reconciliationError,
    confirmationBusy,
    confirmationError,
    closeReconciliation,
    resetEarnings,
    abortEarnings,
    loadEarnings,
    openReconciliation,
  }
}
