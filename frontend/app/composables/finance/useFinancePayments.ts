import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { ref, shallowRef, type ComputedRef, type Ref } from 'vue'
import { financeError, type FinanceError, type FinanceInvoice, type FinanceMode } from '~/lib/finance'
import { voidPayment } from '~/lib/finance-actions'
import { parsePayments, type Payment } from '~/lib/finance-details'
import { sessionRequest } from '~/lib/order-request'

export interface FinancePaymentsDeps {
  client: SupabaseClient | null
  session: Ref<Session | null>
  authenticated: ComputedRef<boolean>
  permissions: ComputedRef<readonly string[]>
  mode: Ref<FinanceMode>
  modes: Ref<FinanceMode[]>
  invoices: Ref<FinanceInvoice[]>
  onDenied: (error: unknown) => void
  onReceipt: (message: string) => void
}

/** Manages invoice payment inspection and reversal lifecycle for the finance workspace. */
export function useFinancePayments(deps: FinancePaymentsDeps) {
  const selectedInvoice = ref('')
  const payments = shallowRef<Payment[]>([])
  const paymentError = ref<FinanceError>()
  const paymentLoading = ref(false)
  let paymentController: AbortController | undefined
  const reversing = ref(false)
  const reverseError = ref(false)

  function clearPayments() {
    reversing.value = reverseError.value = false
    paymentController?.abort()
    selectedInvoice.value = ''
    payments.value = []
    paymentError.value = undefined
    paymentLoading.value = false
  }

  async function reverse(item: FinanceInvoice, payment: Payment, reason: string) {
    const signal = paymentController?.signal
    if (
      !signal ||
      signal.aborted ||
      reversing.value ||
      !deps.client ||
      !deps.session.value ||
      !deps.authenticated.value ||
      deps.mode.value !== 'staff' ||
      selectedInvoice.value !== item.id ||
      !payments.value.includes(payment)
    )
      return
    reversing.value = true
    reverseError.value = false
    try {
      await voidPayment(
        { client: deps.client, session: deps.session.value, permissions: deps.permissions.value, signal },
        item,
        payment,
        reason,
      )
      if (!signal.aborted) deps.onReceipt('Zahlung storniert.')
    } catch (error) {
      if (!signal.aborted) {
        if (financeError(error) === 'denied') deps.onDenied(error)
        else reverseError.value = true
      }
    } finally {
      if (!signal.aborted) reversing.value = false
    }
  }

  async function showPayments(invoice: FinanceInvoice, retry = false) {
    const owner = deps.session.value
    if (
      reversing.value ||
      !owner ||
      !deps.client ||
      !deps.modes.value.includes(deps.mode.value) ||
      !deps.invoices.value.includes(invoice)
    )
      return
    const close = !retry && selectedInvoice.value === invoice.id
    clearPayments()
    if (close) return
    selectedInvoice.value = invoice.id
    paymentController = new AbortController()
    const { signal } = paymentController
    paymentLoading.value = true
    try {
      const data = await sessionRequest(
        deps.client,
        owner,
        'invoice_payments',
        { p_invoice_id: invoice.id },
        signal,
      )
      if (!signal.aborted) payments.value = parsePayments(data, invoice)
    } catch (error) {
      if (!signal.aborted) paymentError.value = financeError(error)
    } finally {
      if (!signal.aborted) paymentLoading.value = false
    }
  }

  return {
    selectedInvoice,
    payments,
    paymentError,
    paymentLoading,
    reversing,
    reverseError,
    clearPayments,
    reverse,
    showPayments,
  }
}
