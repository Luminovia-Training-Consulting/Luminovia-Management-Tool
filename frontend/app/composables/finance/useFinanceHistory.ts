import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { reactive, ref, shallowRef, type ComputedRef, type Ref } from 'vue'
import {
  invoicePage,
  invoiceRequest,
  linkedInvoice,
  type FinanceCursor,
  type FinanceFilters,
  type FinanceInvoice,
  type FinanceMode,
} from '~/lib/finance'
import { jobId } from '~/lib/jobs'
import { sessionRequest } from '~/lib/order-request'

export interface FinanceHistoryDeps {
  client: SupabaseClient | null
  session: Ref<Session | null>
  actor: ComputedRef<string | undefined>
  mode: Ref<FinanceMode>
  modes: Ref<FinanceMode[]>
  linked: ComputedRef<unknown>
  onBeforeLoad: () => void
  onFail: (error: unknown) => void
}

/** Manages filtered and paginated invoice history loading for personal and staff finance views. */
export function useFinanceHistory(deps: FinanceHistoryDeps) {
  const invoices = shallowRef<FinanceInvoice[]>([])
  const cursor = shallowRef<FinanceCursor | null>(null)
  const loading = ref(false)
  const initial: FinanceFilters = { search: '', status: '', currency: '' }
  const fields = reactive<FinanceFilters>({ ...initial })
  let filters: FinanceFilters = initial
  let history: AbortController | undefined

  function resetFields() {
    Object.assign(fields, initial)
  }

  function resetHistory() {
    history?.abort()
    invoices.value = []
    cursor.value = null
    loading.value = false
  }

  function abortHistory() {
    history?.abort()
  }

  async function loadHistory(append = false) {
    const owner = deps.actor.value
    const current = deps.mode.value
    if (
      !owner ||
      !deps.client ||
      !deps.modes.value.includes(current) ||
      (append && (!cursor.value || loading.value))
    )
      return
    history?.abort()
    history = new AbortController()
    const { signal } = history
    loading.value = true
    if (!append) {
      deps.onBeforeLoad()
      filters = { ...fields }
      invoices.value = []
      cursor.value = null
    }
    try {
      if (!deps.session.value) return
      if (deps.linked.value !== undefined) {
        const id = jobId(deps.linked.value)
        if (!id) return
        const result = await sessionRequest(
          deps.client,
          deps.session.value,
          'invoice_record',
          { p_all: current === 'staff', p_invoice_id: id },
          signal,
        )
        if (!signal.aborted) invoices.value = linkedInvoice(result, owner, current, id)
        return
      }
      const req = invoiceRequest(current, filters, cursor.value)
      const data = await sessionRequest(
        deps.client,
        deps.session.value,
        'invoice_history',
        { ...req, p_filters: { ...req.p_filters, label: '' } },
        signal,
      )
      if (signal.aborted) return
      const page = invoicePage(data, owner, current, invoices.value)
      invoices.value = [...invoices.value, ...page.items]
      cursor.value = page.next_cursor
    } catch (error) {
      if (!signal.aborted) deps.onFail(error)
    } finally {
      if (!signal.aborted) loading.value = false
    }
  }

  return {
    invoices,
    cursor,
    loading,
    fields,
    resetFields,
    resetHistory,
    abortHistory,
    loadHistory,
  }
}
