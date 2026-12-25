import { useRoute, useRouter, useRuntimeConfig } from '#app'
import { computed, onMounted, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { downloadCsv } from '~/lib/csv-export'
import { downloadVersion, saveBlob } from '~/lib/document-download'
import { financeError, type FinanceError } from '~/lib/finance'
import { requestKey, type Attempt } from '~/lib/finance-actions'
import { downloadAccounting, downloadDatevCsv } from '~/lib/finance-csv'
import { ledgerExport, ledgerPage, ledgerSources } from '~/lib/finance-ledger'
import {
  accountingAccessSchema,
  accountingAmount,
  accountingCents,
  type AccountingRequestSource,
  type CustomerSettlement,
  type LedgerRow,
  type SettlementInvoice,
} from '~/lib/finance-ledger-schema'
import type { FinanceRequest, FinanceScope } from '~/lib/finance-routes'
import { linkedSettlement } from '~/lib/finance-settlement'

export const ledgerSourceLabels: Record<AccountingRequestSource, string> = {
  own: 'Meine Rechnungen',
  company: 'Firmenrechnungen',
  customer: 'Kundenrechnungen',
  lecturer_all: 'Dozentenrechnungen',
}

export const ledgerStatuses = {
  submitted: 'Eingereicht',
  approved: 'Freigegeben',
  paid: 'Bezahlt',
  rejected: 'Abgelehnt',
  cancelled: 'Storniert',
  registered: 'Erfasst',
  partially_paid: 'Teilbezahlt',
}

export type LedgerStatusFilter = 'all' | 'open' | 'paid' | 'submitted' | 'closed'

export function useFinanceLedger(props: {
  request: FinanceRequest
  scope: FinanceScope
  exportsOnly: boolean
}) {
  const client = usePortal()
  const { session } = usePortalAuth()
  const config = useRuntimeConfig().public
  const controller = new AbortController()
  let loadController: AbortController | undefined
  onScopeDispose(() => {
    loadController?.abort()
    controller.abort()
  })

  const busy = ref(false)
  const failure = ref<FinanceError>()
  const search = ref('')
  const statusFilter = ref<LedgerStatusFilter>('all')
  const applied = ref('')
  const sources = shallowRef<AccountingRequestSource[]>([])
  const source = ref<AccountingRequestSource>()
  const rows = shallowRef<LedgerRow[]>([])
  const more = ref(false)
  const selected = shallowRef<string[]>([])
  const success = ref('')
  const errorText = ref('')
  const canJournal = ref(false)
  const manager = ref(false)
  const route = useRoute()
  const router = useRouter()
  const panel = shallowRef<SettlementInvoice | 'new'>()
  const initial = shallowRef<CustomerSettlement>()
  const linked = computed(
    () => props.scope === 'staff' && !props.exportsOnly && route.query.customerInvoice !== undefined,
  )
  const saved = ref(false)
  let attempt: Attempt | undefined
  let reloadingAfterLinked = false

  const filteredRows = computed(() =>
    rows.value.filter((row) => {
      if (statusFilter.value === 'all') return true
      if (statusFilter.value === 'open') {
        return row.status === 'approved' || row.status === 'registered' || row.status === 'partially_paid'
      }
      if (statusFilter.value === 'paid') return row.status === 'paid'
      if (statusFilter.value === 'submitted') return row.status === 'submitted'
      return row.status === 'cancelled' || row.status === 'rejected'
    }),
  )

  const selectedRows = computed(() => {
    const set = new Set(selected.value)
    return filteredRows.value.filter((row) => set.has(row.id))
  })

  watch(filteredRows, (next) => {
    const valid = new Set(next.map((row) => row.id))
    const pruned = selected.value.filter((id) => valid.has(id))
    if (pruned.length !== selected.value.length) selected.value = pruned
  })

  const selectedCurrencyTotals = computed(() => {
    const byCurrency = new Map<LedgerRow['currency'], { total: bigint; paid: bigint; outstanding: bigint }>()
    for (const row of selectedRows.value) {
      const entry = byCurrency.get(row.currency) ?? { total: 0n, paid: 0n, outstanding: 0n }
      byCurrency.set(row.currency, {
        total: entry.total + accountingCents(row.recorded_total),
        paid: entry.paid + accountingCents(row.paid_total),
        outstanding: entry.outstanding + accountingCents(row.outstanding_total),
      })
    }
    return [...byCurrency.entries()].map(([currency, sums]) => ({
      currency,
      total: accountingAmount(sums.total),
      paid: accountingAmount(sums.paid),
      outstanding: accountingAmount(sums.outstanding),
    }))
  })

  async function closePanel(shouldReload = false) {
    const wasLinked = linked.value
    panel.value = undefined
    initial.value = undefined
    if (wasLinked) {
      reloadingAfterLinked = true
      try {
        await router.replace({ query: { ...route.query, customerInvoice: undefined }, hash: route.hash })
      } finally {
        reloadingAfterLinked = false
      }
      if (!controller.signal.aborted) void load()
    } else if (shouldReload && !controller.signal.aborted) {
      void load()
    }
  }
  function savedCustomer() {
    saved.value = true
    void closePanel(true)
  }
  watch(
    () => [route.query.customerInvoice, props.scope, props.exportsOnly] as const,
    (next, prev) => {
      if (
        controller.signal.aborted ||
        reloadingAfterLinked ||
        (next[0] === prev[0] && next[1] === prev[1] && next[2] === prev[2])
      ) {
        return
      }
      if (!linked.value || next[0] !== prev[0] || next[1] !== prev[1] || next[2] !== prev[2]) {
        panel.value = undefined
        initial.value = undefined
      }
      void load()
    },
  )
  function denied() {
    panel.value = undefined
    initial.value = undefined
    manager.value = false
    failure.value = 'denied'
    rows.value = []
  }

  async function load(append = false) {
    if (append && busy.value) return
    if (!append) {
      loadController?.abort()
    }
    const reqCtrl = new AbortController()
    loadController = reqCtrl
    const activeLinked = linked.value
    busy.value = true
    failure.value = undefined
    errorText.value = ''
    success.value = ''
    if (!append) {
      rows.value = []
      selected.value = []
      more.value = false
      applied.value = search.value.trim()
      if (!activeLinked) {
        panel.value = undefined
        initial.value = undefined
      }
    }
    try {
      if (!append) {
        const rights = accountingAccessSchema.parse(await props.request('accounting_access'))
        if (controller.signal.aborted || reqCtrl.signal.aborted) return
        canJournal.value =
          props.scope === 'staff' && (rights.can_manage_customer_invoices || rights.can_export_all_lecturers)
        manager.value = props.scope === 'staff' && rights.can_manage_customer_invoices
        sources.value = ledgerSources(props.scope, rights)
        if (
          activeLinked &&
          props.scope === 'staff' &&
          rights.can_manage_customer_invoices &&
          sources.value.includes('customer')
        ) {
          source.value = 'customer'
        } else if (!source.value || !sources.value.includes(source.value)) {
          source.value = sources.value[0]
        }
      }
      const current = source.value
      if (!current || !sources.value.includes(current)) {
        failure.value = 'denied'
        return
      }
      if (activeLinked) {
        if (!manager.value || current !== 'customer') {
          denied()
          return
        }
        const snapshot = await linkedSettlement(props.request, route.query.customerInvoice)
        if (controller.signal.aborted || reqCtrl.signal.aborted) return
        initial.value = snapshot.data
        panel.value = snapshot.invoice
        return
      }
      const result = await ledgerPage(props.request, current, applied.value, rows.value.at(-1))
      if (controller.signal.aborted || reqCtrl.signal.aborted) return
      const known = new Set(rows.value.map((row) => row.id))
      if (result.items.some((item) => known.has(item.id))) throw new Error('duplicate_invoice')
      rows.value = rows.value.concat(result.items)
      more.value = result.has_more
    } catch (error) {
      if (controller.signal.aborted || reqCtrl.signal.aborted) return
      failure.value = financeError(error)
      rows.value = []
      selected.value = []
      more.value = false
    } finally {
      if (loadController === reqCtrl) {
        loadController = undefined
        busy.value = false
      }
    }
  }

  function switchSource(value?: string) {
    const next = sources.value.find((item) => item === value)
    if (!next || busy.value) return
    source.value = next
    statusFilter.value = 'all'
    void load()
  }
  function toggle(id: string) {
    if (busy.value) return
    success.value = ''
    if (selected.value.includes(id)) selected.value = selected.value.filter((item) => item !== id)
    else if (!props.exportsOnly || selected.value.length < 100) selected.value = [...selected.value, id]
  }
  function selectAllLoaded() {
    if (busy.value) return
    success.value = ''
    const unique: string[] = []
    const seen = new Set<string>()
    for (const row of filteredRows.value) {
      if (seen.has(row.id)) continue
      seen.add(row.id)
      unique.push(row.id)
      if (props.exportsOnly && unique.length >= 100) break
    }
    selected.value = unique
  }
  function clearSelection() {
    if (busy.value) return
    success.value = ''
    selected.value = []
  }
  function exportClientList(format: 'csv' | 'json') {
    const targets = selectedRows.value.length ? selectedRows.value : filteredRows.value
    if (!targets.length || props.exportsOnly) return
    if (format === 'json') {
      saveBlob(
        new Blob([JSON.stringify(targets, null, 2)], { type: 'application/json;charset=utf-8' }),
        'luminovia-rechnungsbuch.json',
      )
      return
    }
    downloadCsv(
      'luminovia-rechnungsbuch.csv',
      [
        'Nummer',
        'Art',
        'Organisation',
        'Status',
        'Ausgestellt',
        'Fällig',
        'Währung',
        'Gesamt',
        'Bezahlt',
        'Offen',
      ],
      targets.map((row) => [
        row.number,
        row.kind,
        row.organisation_name ?? '',
        ledgerStatuses[row.status],
        row.issued_on,
        row.due_on,
        row.currency,
        row.recorded_total,
        row.paid_total,
        row.outstanding_total,
      ]),
    )
  }
  async function exportSelection(format: 'csv' | 'json') {
    if (!props.exportsOnly) {
      exportClientList(format)
      return
    }
    const current = source.value
    if (
      busy.value ||
      !current ||
      !selected.value.length ||
      !sources.value.includes(current) ||
      !selected.value.every((id) => rows.value.some((row) => row.id === id))
    )
      return
    busy.value = true
    success.value = ''
    errorText.value = ''
    try {
      const ids = [...selected.value].sort()
      attempt = requestKey([current, ids], attempt)
      const snapshot = await ledgerExport(props.request, current, ids, attempt.key)
      controller.signal.throwIfAborted()
      if (!navigator.onLine) throw new Error('offline')
      downloadAccounting(snapshot, format)
      // Keep retries idempotent while letting a later explicit export read updated amounts.
      attempt = undefined
      success.value = 'Export erstellt · ' + snapshot.id
    } catch (error) {
      if (financeError(error) === 'denied') {
        failure.value = 'denied'
        rows.value = []
        selected.value = []
      } else errorText.value = 'Export nicht bestätigt. Bitte mit derselben Auswahl erneut versuchen.'
    } finally {
      busy.value = false
    }
  }
  async function pdf(row: LedgerRow) {
    if (!client || !session.value || busy.value) return
    busy.value = true
    errorText.value = ''
    try {
      await downloadVersion({
        client,
        config,
        session: session.value,
        signal: controller.signal,
        documentId: row.document_id,
        versionId: row.document_version_id,
        sha256: row.document_sha256,
        name: 'Rechnung-' + row.number + '.pdf',
      })
    } catch {
      errorText.value = 'Die geprüfte Rechnungsdatei ist nicht verfügbar.'
    } finally {
      busy.value = false
    }
  }

  function exportDatev() {
    if (props.exportsOnly) return
    const targets = selectedRows.value.length ? selectedRows.value : filteredRows.value
    if (!targets.length) return
    downloadDatevCsv(
      'luminovia-rechnungsbuch-datev.csv',
      targets.map((row) => ({
        amount: row.recorded_total,
        // Customer invoice: Soll 10000 (Debitor) / Haben 8400 (Erlöse 19% USt).
        // Lecturer invoice: Soll 3100 (Fremdleistungen) / Haben 70000 (Kreditor).
        // Cancelled invoices flip S -> H as reversal entries.
        debitCredit: row.status === 'cancelled' ? 'H' : 'S',
        currency: row.currency,
        documentDate: row.issued_on,
        reference: row.number,
        bookingText: `${row.number} ${row.organisation_name ?? ''}`.trim(),
        account: row.kind === 'customer_invoice' ? '10000' : '3100',
        contraAccount: row.kind === 'customer_invoice' ? '8400' : '70000',
      })),
      { description: 'Rechnungsbuch' },
    )
  }

  onMounted(() => load())

  return {
    busy,
    failure,
    search,
    statusFilter,
    sources,
    source,
    rows,
    filteredRows,
    more,
    selected,
    selectedCurrencyTotals,
    success,
    errorText,
    canJournal,
    manager,
    panel,
    initial,
    linked,
    saved,
    closePanel,
    savedCustomer,
    denied,
    load,
    switchSource,
    toggle,
    selectAllLoaded,
    clearSelection,
    exportSelection,
    exportDatev,
    pdf,
  }
}
