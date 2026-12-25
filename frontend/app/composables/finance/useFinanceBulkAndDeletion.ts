import { computed, onScopeDispose, ref, shallowRef, watch, type ComputedRef, type Ref } from 'vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { deletionAccess, type DeletionContext } from '~/lib/entity-removal'
import type { FinanceInvoice, FinanceMode } from '~/lib/finance'
import { recordPaymentsBatch, requestKey, reviewInvoicesBatch, saveLabelsBatch } from '~/lib/finance-actions'
import { accountingAmount, accountingCents } from '~/lib/finance-ledger-schema'
import { invalidateDomainQueries } from '~/lib/query-client'

export function useFinanceBulkAndDeletion(opts: {
  mode: Ref<FinanceMode>
  permissions: ComputedRef<readonly string[]>
  refresh: (target: FinanceMode) => Promise<void>
}) {
  const portal = usePortal()
  const { session } = usePortalAuth()

  const bulkBusy = ref(false)
  const bulkMessage = ref('')
  const bulkError = ref('')
  let bulkController: AbortController | undefined

  const canDeleteInvoices = ref(false)
  const deletionCtx = shallowRef<DeletionContext>()
  const invoiceDeleteQueue = shallowRef<FinanceInvoice[]>([])
  const invoiceDeleteTotal = ref(0)
  const invoiceDeleteDone = ref(0)
  let advancingInvoiceDelete = false
  let deletionController: AbortController | undefined

  const activeDeleteInvoice = computed(() => invoiceDeleteQueue.value[0])

  function resetBulkFeedback() {
    bulkController?.abort()
    bulkController = undefined
    bulkBusy.value = false
    bulkMessage.value = ''
    bulkError.value = ''
  }

  function resetDeletionQueue() {
    invoiceDeleteQueue.value = []
    invoiceDeleteTotal.value = 0
    invoiceDeleteDone.value = 0
    advancingInvoiceDelete = false
  }

  function resetDeletionAccess() {
    deletionController?.abort()
    deletionController = undefined
    deletionCtx.value = undefined
    canDeleteInvoices.value = false
    resetDeletionQueue()
  }

  watch(
    [opts.mode, () => session.value?.user.id, () => Boolean(portal)],
    ([activeMode, userId, hasPortal]) => {
      resetDeletionAccess()
      if (activeMode !== 'staff' || !userId || !hasPortal || !portal || !session.value) return
      const ctrl = new AbortController()
      deletionController = ctrl
      const ctx: DeletionContext = { client: portal, session: session.value, signal: ctrl.signal }
      deletionCtx.value = ctx
      void deletionAccess(ctx)
        .then((access) => {
          if (!ctrl.signal.aborted && access.can_admin && access.kinds.includes('invoice')) {
            canDeleteInvoices.value = true
          }
        })
        .catch(() => {
          if (!ctrl.signal.aborted) canDeleteInvoices.value = false
        })
    },
    { immediate: true },
  )

  onScopeDispose(() => {
    bulkController?.abort()
    deletionController?.abort()
  })

  function startBulkInvoiceDelete(targets: FinanceInvoice[]) {
    if (
      opts.mode.value !== 'staff' ||
      !canDeleteInvoices.value ||
      !targets.length ||
      !session.value ||
      !portal
    ) {
      return
    }
    if (!deletionCtx.value || deletionCtx.value.signal.aborted) {
      deletionController?.abort()
      const ctrl = new AbortController()
      deletionController = ctrl
      deletionCtx.value = { client: portal, session: session.value, signal: ctrl.signal }
    } else {
      deletionCtx.value = { ...deletionCtx.value, session: session.value }
    }
    bulkMessage.value = ''
    bulkError.value = ''
    invoiceDeleteTotal.value = targets.length
    invoiceDeleteDone.value = 0
    advancingInvoiceDelete = false
    invoiceDeleteQueue.value = [...targets]
  }

  function finishInvoiceDeleteQueue(finished: number) {
    resetDeletionQueue()
    if (finished > 0) {
      bulkMessage.value =
        finished === 1 ? 'Rechnung endgültig gelöscht.' : `${finished} Rechnungen endgültig gelöscht.`
      invalidateDomainQueries('finance:')
      void opts.refresh(opts.mode.value)
    }
  }

  function skipInvoiceDelete() {
    if (!invoiceDeleteQueue.value.length) return
    advancingInvoiceDelete = false
    const rest = invoiceDeleteQueue.value.slice(1)
    if (!rest.length) finishInvoiceDeleteQueue(invoiceDeleteDone.value)
    else invoiceDeleteQueue.value = rest
  }

  function onInvoiceDeleted() {
    if (!invoiceDeleteQueue.value.length) return
    advancingInvoiceDelete = true
    invoiceDeleteDone.value++
    const rest = invoiceDeleteQueue.value.slice(1)
    if (!rest.length) finishInvoiceDeleteQueue(invoiceDeleteDone.value)
    else invoiceDeleteQueue.value = rest
  }

  function onInvoiceDeleteOpen(open: boolean) {
    if (open) return
    if (advancingInvoiceDelete) {
      advancingInvoiceDelete = false
      return
    }
    if (invoiceDeleteQueue.value.length) finishInvoiceDeleteQueue(invoiceDeleteDone.value)
  }

  async function handleBulkInvoiceReview(
    targets: FinanceInvoice[],
    nextStatus: 'approved' | 'rejected' | 'cancelled',
    note: string,
  ) {
    if (!portal || !session.value || opts.mode.value !== 'staff' || !targets.length || bulkBusy.value) return
    bulkController?.abort()
    const ctrl = new AbortController()
    bulkController = ctrl
    bulkBusy.value = true
    bulkMessage.value = ''
    bulkError.value = ''
    const ctx = {
      client: portal,
      session: session.value,
      permissions: opts.permissions.value,
      signal: ctrl.signal,
    }
    try {
      const { okCount, failedNumbers } = await reviewInvoicesBatch(ctx, targets, nextStatus, note, 4)
      if (ctrl.signal.aborted) return
      if (okCount > 0) {
        bulkMessage.value =
          nextStatus === 'approved'
            ? `${okCount} Rechnung(en) freigegeben.`
            : nextStatus === 'cancelled'
              ? `${okCount} Rechnung(en) storniert.`
              : `${okCount} Rechnung(en) abgelehnt.`
        invalidateDomainQueries('finance:')
      }
      if (failedNumbers.length) {
        bulkError.value = `Nicht aktualisiert: ${failedNumbers.join(', ')}.`
      }
      await opts.refresh(opts.mode.value)
    } finally {
      if (bulkController === ctrl) {
        bulkController = undefined
        if (!ctrl.signal.aborted) bulkBusy.value = false
      }
    }
  }

  async function handleBulkInvoiceLabels(targets: FinanceInvoice[], labelsText: string) {
    if (!portal || !session.value || opts.mode.value !== 'staff' || !targets.length || bulkBusy.value) return
    bulkController?.abort()
    const ctrl = new AbortController()
    bulkController = ctrl
    bulkBusy.value = true
    bulkMessage.value = ''
    bulkError.value = ''
    const ctx = {
      client: portal,
      session: session.value,
      permissions: opts.permissions.value,
      signal: ctrl.signal,
    }
    try {
      const { okCount, failedNumbers } = await saveLabelsBatch(ctx, opts.mode.value, targets, labelsText, 4)
      if (ctrl.signal.aborted) return
      if (okCount > 0) {
        bulkMessage.value = `Schlagwörter für ${okCount} Rechnung(en) gespeichert.`
        invalidateDomainQueries('finance:')
      }
      if (failedNumbers.length) bulkError.value = `Nicht aktualisiert: ${failedNumbers.join(', ')}.`
      await opts.refresh(opts.mode.value)
    } finally {
      if (bulkController === ctrl) {
        bulkController = undefined
        if (!ctrl.signal.aborted) bulkBusy.value = false
      }
    }
  }

  async function handleBulkInvoicePay(targets: FinanceInvoice[], paidAt: string, reference: string) {
    if (!portal || !session.value || opts.mode.value !== 'staff' || !targets.length || bulkBusy.value) return
    bulkController?.abort()
    const ctrl = new AbortController()
    bulkController = ctrl
    bulkBusy.value = true
    bulkMessage.value = ''
    bulkError.value = ''
    const ctx = {
      client: portal,
      session: session.value,
      permissions: opts.permissions.value,
      signal: ctrl.signal,
    }
    try {
      const { okCount, failedNumbers } = await recordPaymentsBatch(
        ctx,
        targets,
        paidAt,
        reference,
        (invoice) => {
          const openCents =
            accountingCents(invoice.total_amount.toFixed(2)) - accountingCents(invoice.paid_amount.toFixed(2))
          return openCents > 0n ? accountingAmount(openCents) : null
        },
        (args) => requestKey(args, undefined),
        4,
      )
      if (ctrl.signal.aborted) return
      if (okCount > 0) {
        bulkMessage.value = `${okCount} Rechnung(en) als bezahlt markiert.`
        invalidateDomainQueries('finance:')
      }
      if (failedNumbers.length) bulkError.value = `Zahlung nicht erfasst: ${failedNumbers.join(', ')}.`
      await opts.refresh(opts.mode.value)
    } finally {
      if (bulkController === ctrl) {
        bulkController = undefined
        if (!ctrl.signal.aborted) bulkBusy.value = false
      }
    }
  }

  return {
    bulkBusy,
    bulkMessage,
    bulkError,
    canDeleteInvoices,
    deletionCtx,
    invoiceDeleteQueue,
    invoiceDeleteTotal,
    invoiceDeleteDone,
    activeDeleteInvoice,
    startBulkInvoiceDelete,
    skipInvoiceDelete,
    onInvoiceDeleted,
    onInvoiceDeleteOpen,
    handleBulkInvoiceReview,
    handleBulkInvoiceLabels,
    handleBulkInvoicePay,
    resetBulkFeedback,
  }
}
