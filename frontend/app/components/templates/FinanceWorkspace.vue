<script setup lang="ts">
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { Printer, ReceiptText } from 'lucide-vue-next'
import { z } from 'zod'
import ExportButton from '~/components/atoms/ExportButton.vue'
import FinanceKpi from '~/components/atoms/FinanceKpi.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FinanceWorkspaceHeader from '~/components/molecules/FinanceWorkspaceHeader.vue'
import PanelDrawer from '~/components/molecules/PanelDrawer.vue'
const FinanceEarnings = defineAsyncComponent(() => import('~/components/organisms/FinanceEarnings.vue'))
const FinanceSettlementJournalCard = defineAsyncComponent(
  () => import('~/components/organisms/FinanceSettlementJournalCard.vue'),
)
import FinanceInvoiceList from '~/components/organisms/FinanceInvoiceList.vue'
import FinanceNavigation from '~/components/organisms/FinanceNavigation.vue'
const FinanceReconciliation = defineAsyncComponent(
  () => import('~/components/organisms/FinanceReconciliation.vue'),
)
import FinanceTotals from '~/components/organisms/FinanceTotals.vue'
const FinanceActionPanel = defineAsyncComponent(() => import('~/components/templates/FinanceActionPanel.vue'))
const FinanceExpenses = defineAsyncComponent(() => import('~/components/templates/FinanceExpenses.vue'))
const FinanceReviews = defineAsyncComponent(() => import('~/components/templates/FinanceReviews.vue'))
const FinanceSeries = defineAsyncComponent(() => import('~/components/templates/FinanceSeries.vue'))
const FinanceTimesheets = defineAsyncComponent(() => import('~/components/templates/FinanceTimesheets.vue'))
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import { useFinanceWorkspace } from '~/composables/useFinanceWorkspace'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { saveBlob } from '~/lib/document-download'
import { financeCurrencies, financeError, money, type FinanceError, type FinanceInvoice } from '~/lib/finance'
import { paymentRequest, recordPayment, requestKey, reviewInvoice, saveLabels } from '~/lib/finance-actions'
import { downloadDatevCsv } from '~/lib/finance-csv'
import { journalDownload, readJournal } from '~/lib/finance-journal'
import { accountingAmount, accountingCents } from '~/lib/finance-ledger-schema'
import { sessionRequest } from '~/lib/order-request'
import { scopedRpc, type ScopedRpc } from '~/lib/scoped-rpc'
import {
  filterSettlementJournal,
  type SettlementJournalFile,
  type SettlementJournalFilter,
} from '../../../shared/finance/settlement-journal'
import {
  settlementJournalPeriodSchema,
  type SettlementJournal,
} from '../../../shared/finance/settlement-journal-schema'
import type { DashboardFinancialSummaryRow } from '../../../shared/generated/rust'

const {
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
  invoices,
  cursor,
  loading,
  fields,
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
  canSubmit,
  series,
  panel,
  saved,
  selectedInvoice,
  payments,
  paymentError,
  paymentLoading,
  reversing,
  reverseError,
  closeSeries,
  seriesSaved,
  closePanel,
  closeReconciliation,
  receipt,
  reverse,
  showPayments,
  loadEarnings,
  openReconciliation,
  loadHistory,
  refresh,
  switchMode,
  clearClaim,
} = useFinanceWorkspace()

const portal = usePortal()
const { session } = usePortalAuth()
const summaryOpen = ref(false)
const summaryLoaded = ref(false)
const summaryLoading = ref(false)
const summaryError = ref<FinanceError>()
const summarySchema = z.array(
  z.object({
    kind: z.enum(['platform', 'client', 'lecturer']),
    currency: z.enum(financeCurrencies),
    amount: z.number(),
    accepted_gross: z.number().nullable(),
    organisation_id: z.string().nullable(),
    organisation_name: z.string().nullable(),
  }),
)
type SummaryRow = z.infer<typeof summarySchema>[number] & DashboardFinancialSummaryRow
const summaryRows = shallowRef<SummaryRow[]>([])
const visibleSummaryRows = computed(() =>
  summaryRows.value.filter((row) =>
    mode.value === 'personal' ? row.kind === 'lecturer' : row.kind !== 'lecturer',
  ),
)
let summaryController: AbortController | undefined
let bulkController: AbortController | undefined
const bulkBusy = ref(false)
const bulkMessage = ref('')
const bulkError = ref('')
const expensesExpanded = ref(false)
const reviewsExpanded = ref(false)

const todayIso = new Date().toISOString().slice(0, 10)
const activeTab = ref<'overview' | 'timesheets' | 'journal'>('overview')
const journalFrom = ref(todayIso.slice(0, 8) + '01')
const journalTo = ref(todayIso)
const journalSearch = ref('')
const journalReport = shallowRef<SettlementJournal>()
const journalLoading = ref(false)
const journalError = ref<FinanceError>()
let journalController: AbortController | undefined

const canViewSettlementJournal = computed(
  () =>
    mode.value === 'staff' &&
    (permissions.value.includes('finance.manage') || permissions.value.includes('finance.gross.read')),
)
const journalPeriodValid = computed(
  () => settlementJournalPeriodSchema.safeParse({ p_from: journalFrom.value, p_to: journalTo.value }).success,
)

async function loadJournal() {
  if (!portal || !session.value || !canViewSettlementJournal.value) {
    journalError.value = 'denied'
    return
  }
  const parsed = settlementJournalPeriodSchema.safeParse({
    p_from: journalFrom.value,
    p_to: journalTo.value,
  })
  if (!parsed.success) return
  journalController?.abort()
  const controller = new AbortController()
  journalController = controller
  journalLoading.value = true
  journalError.value = undefined
  try {
    const ctx = {
      client: portal,
      session: session.value,
      permissions: permissions.value,
      signal: controller.signal,
    }
    const rpc: ScopedRpc = (method, ...args) => scopedRpc(ctx, method, ...args)
    const report = await readJournal(rpc, parsed.data)
    if (controller.signal.aborted) return
    journalReport.value = report
  } catch (error) {
    if (!controller.signal.aborted) journalError.value = financeError(error)
  } finally {
    if (!controller.signal.aborted) journalLoading.value = false
  }
}

const tablistRef = ref<HTMLElement>()
type FinanceTabId = 'overview' | 'timesheets' | 'journal'
const tabOrder = computed<FinanceTabId[]>(() =>
  canViewSettlementJournal.value ? ['overview', 'timesheets', 'journal'] : ['overview', 'timesheets'],
)

function selectTab(next: FinanceTabId, focus = false) {
  activeTab.value = next
  if (next === 'journal' && !journalReport.value && !journalLoading.value) {
    void loadJournal()
  }
  if (focus) {
    tablistRef.value?.querySelector<HTMLElement>(`#finance-tab-${next}`)?.focus()
  }
}

function onTabKeydown(event: KeyboardEvent) {
  const order = tabOrder.value
  const index = order.indexOf(activeTab.value)
  if (index < 0) return
  let nextIndex = index
  if (event.key === 'ArrowRight') nextIndex = (index + 1) % order.length
  else if (event.key === 'ArrowLeft') nextIndex = (index - 1 + order.length) % order.length
  else if (event.key === 'Home') nextIndex = 0
  else if (event.key === 'End') nextIndex = order.length - 1
  else return
  event.preventDefault()
  selectTab(order[nextIndex]!, true)
}

function exportInvoicesDatev() {
  if (!invoices.value.length) return
  downloadDatevCsv(
    `luminovia-rechnungen-datev-${todayIso}.csv`,
    invoices.value.map((inv) => ({
      amount: inv.total_amount.toFixed(2),
      debitCredit: mode.value === 'personal' ? 'S' : 'H',
      currency: inv.currency,
      documentDate: inv.issued_on,
      reference: inv.number,
      bookingText: `${inv.number} ${inv.user_name}`.trim(),
      account: mode.value === 'personal' ? '8400' : '4900',
      contraAccount: mode.value === 'personal' ? '10000' : '70000',
    })),
    { description: 'Luminovia Rechnungen' },
  )
}

function printSummary() {
  window.print()
}

async function handleBulkInvoiceReview(
  targets: FinanceInvoice[],
  nextStatus: 'approved' | 'rejected' | 'cancelled',
  note: string,
) {
  if (!portal || !session.value || mode.value !== 'staff' || !targets.length || bulkBusy.value) return
  bulkController?.abort()
  const ctrl = new AbortController()
  bulkController = ctrl
  bulkBusy.value = true
  bulkMessage.value = ''
  bulkError.value = ''
  const ctx = {
    client: portal,
    session: session.value,
    permissions: permissions.value,
    signal: ctrl.signal,
  }
  let okCount = 0
  const failedNumbers: string[] = []
  try {
    for (const invoice of targets) {
      if (ctrl.signal.aborted) return
      try {
        await reviewInvoice(ctx, invoice, nextStatus, note)
        okCount++
      } catch {
        failedNumbers.push(invoice.number)
      }
    }
    if (ctrl.signal.aborted) return
    if (okCount > 0) {
      bulkMessage.value =
        nextStatus === 'approved'
          ? `${okCount} Rechnung(en) freigegeben.`
          : nextStatus === 'cancelled'
            ? `${okCount} Rechnung(en) storniert.`
            : `${okCount} Rechnung(en) abgelehnt.`
    }
    if (failedNumbers.length) {
      bulkError.value = `Nicht aktualisiert: ${failedNumbers.join(', ')}.`
    }
    await refresh(mode.value)
  } finally {
    if (bulkController === ctrl) {
      bulkController = undefined
      if (!ctrl.signal.aborted) bulkBusy.value = false
    }
  }
}

async function handleBulkInvoiceLabels(targets: FinanceInvoice[], labelsText: string) {
  if (!portal || !session.value || mode.value !== 'staff' || !targets.length || bulkBusy.value) return
  bulkController?.abort()
  const ctrl = new AbortController()
  bulkController = ctrl
  bulkBusy.value = true
  bulkMessage.value = ''
  bulkError.value = ''
  const ctx = {
    client: portal,
    session: session.value,
    permissions: permissions.value,
    signal: ctrl.signal,
  }
  let okCount = 0
  const failedNumbers: string[] = []
  try {
    for (const invoice of targets) {
      if (ctrl.signal.aborted) return
      try {
        await saveLabels(ctx, mode.value, invoice, labelsText)
        okCount++
      } catch {
        failedNumbers.push(invoice.number)
      }
    }
    if (ctrl.signal.aborted) return
    if (okCount > 0) bulkMessage.value = `Schlagwörter für ${okCount} Rechnung(en) gespeichert.`
    if (failedNumbers.length) bulkError.value = `Nicht aktualisiert: ${failedNumbers.join(', ')}.`
    await refresh(mode.value)
  } finally {
    if (bulkController === ctrl) {
      bulkController = undefined
      if (!ctrl.signal.aborted) bulkBusy.value = false
    }
  }
}

async function handleBulkInvoicePay(targets: FinanceInvoice[], paidAt: string, reference: string) {
  if (!portal || !session.value || mode.value !== 'staff' || !targets.length || bulkBusy.value) return
  bulkController?.abort()
  const ctrl = new AbortController()
  bulkController = ctrl
  bulkBusy.value = true
  bulkMessage.value = ''
  bulkError.value = ''
  const ctx = {
    client: portal,
    session: session.value,
    permissions: permissions.value,
    signal: ctrl.signal,
  }
  let okCount = 0
  const failedNumbers: string[] = []
  try {
    for (const invoice of targets) {
      if (ctrl.signal.aborted) return
      const openCents =
        accountingCents(invoice.total_amount.toFixed(2)) - accountingCents(invoice.paid_amount.toFixed(2))
      if (openCents <= 0n) continue
      const amount = accountingAmount(openCents)
      try {
        const attempt = requestKey(paymentRequest(invoice, amount, paidAt, reference), undefined)
        await recordPayment(ctx, invoice, amount, paidAt, reference, attempt)
        okCount++
      } catch {
        failedNumbers.push(invoice.number)
      }
    }
    if (ctrl.signal.aborted) return
    if (okCount > 0) bulkMessage.value = `${okCount} Rechnung(en) als bezahlt markiert.`
    if (failedNumbers.length) bulkError.value = `Zahlung nicht erfasst: ${failedNumbers.join(', ')}.`
    await refresh(mode.value)
  } finally {
    if (bulkController === ctrl) {
      bulkController = undefined
      if (!ctrl.signal.aborted) bulkBusy.value = false
    }
  }
}

const journalKindLabels: Record<SettlementJournal['items'][number]['kind'], string> = {
  customer_credit: 'Kundengutschrift',
  customer_refund: 'Kundenerstattung',
  lecturer_repayment: 'Honorarrückzahlung',
  expense_reimbursement: 'Auslagenerstattung',
}

function journalItemKey(item: SettlementJournal['items'][number]) {
  return `${item.kind}:${item.id}:${item.reverses_id ?? 'orig'}`
}

function exportJournal(
  filter: SettlementJournalFilter,
  file: SettlementJournalFile,
  itemKeys: string[] = [],
  searchQuery = '',
) {
  if (!journalReport.value) return
  let scoped = filterSettlementJournal(journalReport.value, filter)
  const trimmedSearch = searchQuery.trim().toLocaleLowerCase('de')
  const keySet = new Set(itemKeys)
  if (keySet.size > 0 || trimmedSearch) {
    const items = scoped.items.filter((item) => {
      if (keySet.size > 0) return keySet.has(journalItemKey(item))
      const haystack = [
        journalKindLabels[item.kind],
        item.reference,
        item.currency,
        item.amount,
        item.effective_on,
        item.id,
        item.reverses_id ? 'storniert' : 'erfasst',
      ]
        .join(' ')
        .toLocaleLowerCase('de')
      return haystack.includes(trimmedSearch)
    })
    const grouped = new Map<
      string,
      {
        kind: SettlementJournal['items'][number]['kind']
        currency: SettlementJournal['items'][number]['currency']
        recorded: bigint
        reversed: bigint
      }
    >()
    for (const item of items) {
      const bucketKey = `${item.kind}:${item.currency}`
      const entry = grouped.get(bucketKey) ?? {
        kind: item.kind,
        currency: item.currency,
        recorded: 0n,
        reversed: 0n,
      }
      const cents = accountingCents(item.amount)
      if (item.reverses_id) entry.reversed += cents
      else entry.recorded += cents
      grouped.set(bucketKey, entry)
    }
    const totals = [...grouped.values()].map((entry) => {
      const net = entry.recorded - entry.reversed
      return {
        kind: entry.kind,
        currency: entry.currency,
        recorded: accountingAmount(entry.recorded),
        reversed: accountingAmount(entry.reversed),
        net: net < 0n ? `-${accountingAmount(-net)}` : accountingAmount(net),
      }
    })
    scoped = { ...scoped, items, totals }
  }
  const { name, blob } = journalDownload(scoped, { kind: '', currency: '', posting: '' }, file)
  saveBlob(blob, name)
}

async function loadSummary() {
  if (!portal || !session.value) {
    summaryError.value = 'denied'
    return
  }
  summaryController?.abort()
  const controller = new AbortController()
  summaryController = controller
  summaryLoading.value = true
  summaryError.value = undefined
  try {
    const data = await sessionRequest(
      portal,
      session.value,
      'dashboard_financial_summary',
      {},
      controller.signal,
    )
    if (controller.signal.aborted) return
    summaryRows.value = summarySchema.parse(data)
    summaryLoaded.value = true
  } catch (error) {
    if (!controller.signal.aborted) summaryError.value = financeError(error)
  } finally {
    if (!controller.signal.aborted) summaryLoading.value = false
  }
}

function onSummaryToggle(open: boolean) {
  summaryOpen.value = open
  if (open && !summaryLoaded.value && !summaryLoading.value) void loadSummary()
}

let autoEarningsKey = ''
watch(
  [overview, mode, linkedClaim],
  ([current, activeMode, claim]) => {
    if (!current) return
    const key = `${activeMode}:${claim ?? ''}`
    if (earningsOpen.value) {
      autoEarningsKey = key
      return
    }
    if (autoEarningsKey === key || earningsLoading.value) return
    autoEarningsKey = key
    void loadEarnings()
  },
  { immediate: true },
)

watch([mode, () => session.value?.user.id, canViewSettlementJournal], ([nextMode], [prevMode]) => {
  if (nextMode !== prevMode) {
    summaryController?.abort()
    summaryLoaded.value = false
    summaryRows.value = []
    summaryError.value = undefined
    if (summaryOpen.value) void loadSummary()
  }
  journalController?.abort()
  bulkController?.abort()
  bulkMessage.value = ''
  bulkError.value = ''
  journalReport.value = undefined
  journalError.value = undefined
  journalSearch.value = ''
  activeTab.value = 'overview'
})
onScopeDispose(() => {
  summaryController?.abort()
  journalController?.abort()
  bulkController?.abort()
})
</script>

<template>
  <AsyncState v-if="failure" :state="failure" @retry="refresh(mode)" />
  <AsyncState v-else-if="!overview" state="loading" />
  <div v-else class="space-y-5">
    <FinanceNavigation
      :learning="lms"
      :scope="mode"
      :roles="rolesForNavigation"
      :permissions="permissions"
      section="overview"
    />
    <FinanceWorkspaceHeader
      :mode="mode"
      :modes="modes"
      :can-submit="canSubmit"
      @submit="panel = 'new'"
      @switch-mode="switchMode"
      @refresh="refresh(mode)"
    />
    <Alert v-if="saved" tone="success">{{ saved }}</Alert>
    <FinanceSeries
      v-if="series"
      :mode="mode"
      :claim="mode === 'staff' ? series : undefined"
      :can-submit="canSubmit"
      @close="closeSeries"
      @saved="seriesSaved"
    />
    <FinanceActionPanel
      v-if="panel"
      :mode="mode"
      :invoice-id="panel === 'new' ? undefined : panel"
      :claim="linkedClaim"
      @close="closePanel"
      @saved="receipt"
    />
    <PanelDrawer
      :open="!!reconciling"
      title="Auftrag abrechnen und abgleichen"
      :description="reconciling?.title"
      @update:open="!$event && closeReconciliation()"
    >
      <FinanceReconciliation
        :report="reconciliationReport"
        :loading="reconciliationLoading"
        :failure="reconciliationError"
        @retry="reconciling && openReconciliation(reconciling)"
      />
    </PanelDrawer>
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div
        ref="tablistRef"
        class="inline-flex max-w-full flex-wrap items-center gap-1 rounded-2xl border border-hairline bg-surface-muted/80 p-1.5"
        role="tablist"
        aria-label="Finanzansicht"
        @keydown="onTabKeydown"
      >
        <Button
          id="finance-tab-overview"
          type="button"
          role="tab"
          size="sm"
          shape="pill"
          :tabindex="activeTab === 'overview' ? 0 : -1"
          :variant="activeTab === 'overview' ? 'default' : 'ghost'"
          :aria-selected="activeTab === 'overview'"
          aria-controls="finance-panel-overview"
          @click="selectTab('overview')"
        >
          Übersicht & Rechnungen
        </Button>
        <Button
          id="finance-tab-timesheets"
          type="button"
          role="tab"
          size="sm"
          shape="pill"
          :tabindex="activeTab === 'timesheets' ? 0 : -1"
          :variant="activeTab === 'timesheets' ? 'default' : 'ghost'"
          :aria-selected="activeTab === 'timesheets'"
          aria-controls="finance-panel-timesheets"
          @click="selectTab('timesheets')"
        >
          Stundennachweise
        </Button>
        <Button
          v-if="canViewSettlementJournal"
          id="finance-tab-journal"
          type="button"
          role="tab"
          size="sm"
          shape="pill"
          :tabindex="activeTab === 'journal' ? 0 : -1"
          :variant="activeTab === 'journal' ? 'default' : 'ghost'"
          :aria-selected="activeTab === 'journal'"
          aria-controls="finance-panel-journal"
          @click="selectTab('journal')"
        >
          Abrechnungsjournal
        </Button>
      </div>
      <div class="flex flex-wrap items-center gap-2 print:hidden">
        <ExportButton format="csv" :disabled="!invoices.length" @click="exportInvoicesDatev">
          DATEV CSV
        </ExportButton>
        <Button type="button" variant="outline" size="sm" shape="pill" @click="printSummary">
          <Printer aria-hidden="true" />Drucken
        </Button>
      </div>
    </div>
    <div
      v-if="activeTab === 'overview'"
      id="finance-panel-overview"
      role="tabpanel"
      aria-labelledby="finance-tab-overview"
      class="space-y-5"
    >
      <FinanceTotals :overview="overview" />
      <Disclosure
        label="Finanzkennzahlen auf einen Blick"
        trigger-class="text-sm font-semibold"
        content-class="grid gap-3 pt-3"
        @toggle="onSummaryToggle"
      >
        <AsyncState v-if="summaryLoading" state="loading" />
        <AsyncState v-else-if="summaryError" :state="summaryError" @retry="loadSummary" />
        <AsyncState
          v-else-if="summaryLoaded && !visibleSummaryRows.length"
          state="empty"
          message="Keine Finanzkennzahlen verfügbar."
        />
        <div v-else-if="visibleSummaryRows.length" class="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
          <FinanceKpi
            v-for="(row, index) in visibleSummaryRows"
            :key="row.kind + '-' + (row.organisation_id ?? 'all') + '-' + row.currency + '-' + index"
            :tone="row.kind === 'platform' ? 'lilac' : row.kind === 'client' ? 'blue' : 'mint'"
            :label="
              row.kind === 'platform'
                ? `Plattformmarge · ${row.currency}`
                : row.kind === 'client'
                  ? `${row.organisation_name || 'Unternehmen'} · ${row.currency}`
                  : `Honorarsumme · ${row.currency}`
            "
            :value="money(row.amount, row.currency)"
            :hint="
              row.accepted_gross !== null
                ? `Bestätigter Umsatz: ${money(row.accepted_gross, row.currency)}`
                : undefined
            "
          />
        </div>
      </Disclosure>
      <section
        v-if="mode === 'personal' || mode === 'staff' || canSubmit"
        aria-label="Weitere Finanzaktionen"
        class="grid gap-3 rounded-2xl border border-hairline bg-surface-muted/40 p-4"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h3 class="text-xs font-semibold tracking-[0.12em] text-muted-foreground uppercase">
            Weitere Aktionen &amp; Nachweise
          </h3>
          <Button
            v-if="mode === 'personal'"
            variant="tinted"
            shape="pill"
            size="sm"
            @click="series = 'personal'"
            ><ReceiptText aria-hidden="true" />Teil- und Schlussrechnungen</Button
          >
        </div>
        <div :class="['grid gap-3', expensesExpanded || reviewsExpanded ? 'grid-cols-1' : 'md:grid-cols-2']">
          <FinanceExpenses
            v-if="mode === 'staff' || canSubmit"
            :key="mode"
            :mode="mode"
            @expanded="expensesExpanded = $event"
          />
          <FinanceReviews
            v-if="mode === 'staff' || canSubmit"
            :mode="mode"
            :linked="reviewRequest"
            @clear="switchMode(mode)"
            @expanded="reviewsExpanded = $event"
          />
        </div>
      </section>
      <Alert v-if="confirmationBusy" tone="info">Auftragsbestätigung wird geladen …</Alert>
      <Alert v-if="confirmationError" tone="destructive">{{ confirmationError }}</Alert>
      <FinanceEarnings
        v-if="earningsOpen || earningsLoading"
        :rows="earnings"
        :loading="earningsLoading"
        :failure="earningsError"
        :staff="mode === 'staff'"
        :linked="hasClaim"
        @retry="loadEarnings()"
        @reconcile="openReconciliation"
        @series="series = $event"
        @clear="clearClaim"
      />
      <FinanceInvoiceList
        v-model:search="fields.search"
        v-model:status="fields.status"
        v-model:currency="fields.currency"
        :linked="linked !== undefined"
        :loading="loading"
        :invoices="invoices"
        :cursor="cursor"
        :selected-invoice="selectedInvoice"
        :payments="payments"
        :payment-error="paymentError"
        :payment-loading="paymentLoading"
        :reversing="reversing"
        :reverse-error="reverseError"
        :staff="mode === 'staff'"
        :bulk-busy="bulkBusy"
        :bulk-message="bulkMessage"
        :bulk-error="bulkError"
        @filter="loadHistory()"
        @show-all="switchMode(mode)"
        @reverse="reverse"
        @inspect="panel = $event"
        @payments="showPayments($event)"
        @retry-payments="showPayments($event, true)"
        @load-more="loadHistory(true)"
        @bulk-review="handleBulkInvoiceReview"
        @bulk-pay="handleBulkInvoicePay"
        @bulk-labels="handleBulkInvoiceLabels"
      />
    </div>
    <div
      v-else-if="activeTab === 'timesheets'"
      id="finance-panel-timesheets"
      role="tabpanel"
      aria-labelledby="finance-tab-timesheets"
    >
      <FinanceTimesheets :key="mode" :mode="mode" />
    </div>
    <div
      v-else-if="canViewSettlementJournal && activeTab === 'journal'"
      id="finance-panel-journal"
      role="tabpanel"
      aria-labelledby="finance-tab-journal"
    >
      <FinanceSettlementJournalCard
        v-model:from="journalFrom"
        v-model:to="journalTo"
        v-model:search="journalSearch"
        :report="journalReport"
        :loading="journalLoading"
        :error="journalError"
        :period-valid="journalPeriodValid"
        @load="loadJournal"
        @export="exportJournal"
      />
    </div>
  </div>
</template>
