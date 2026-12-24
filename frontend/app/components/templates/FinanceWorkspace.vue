<script setup lang="ts">
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import type { TabsItem } from '@nuxt/ui'
import { z } from 'zod'
import FinanceKpi from '~/components/atoms/FinanceKpi.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import ActiveFilterChips, { type ActiveFilterChip } from '~/components/molecules/ActiveFilterChips.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FinanceExportMenu, { type FinanceExportOption } from '~/components/molecules/FinanceExportMenu.vue'
import FinanceWorkspaceHeader from '~/components/molecules/FinanceWorkspaceHeader.vue'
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
import { portalCardClass } from '~/lib/tones'
import { useFinanceWorkspace } from '~/composables/useFinanceWorkspace'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { saveBlob } from '~/lib/document-download'
import {
  financeCurrencies,
  financeError,
  financeStatuses,
  money,
  type FinanceError,
  type FinanceInvoice,
} from '~/lib/finance'
import { recordPaymentsBatch, requestKey, reviewInvoicesBatch, saveLabelsBatch } from '~/lib/finance-actions'
import { computeOverdueAgingAndDso, computeUnbilledBacklog } from '~/lib/finance-analytics-metrics'
import { downloadDatevCsv } from '~/lib/finance-csv'
import { journalDownload, readJournal } from '~/lib/finance-journal'
import { accountingAmount, accountingCents } from '~/lib/finance-ledger-schema'
import { sessionRequest } from '~/lib/order-request'
import { invalidateDomainQueries, portalDomainKey, swrPortalQuery } from '~/lib/query-client'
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

const todayIso = new Date().toISOString().slice(0, 10)
type FinanceTabId = 'overview' | 'expenses' | 'reviews' | 'timesheets' | 'journal'
const activeTab = ref<FinanceTabId>(reviewRequest.value !== undefined ? 'reviews' : 'overview')
const journalFrom = ref(todayIso.slice(0, 8) + '01')
const journalTo = ref(todayIso)
const journalSearch = ref('')
const journalReport = shallowRef<SettlementJournal>()
const journalLoading = ref(false)
const journalError = ref<FinanceError>()
let journalController: AbortController | undefined

const canAccessSubModules = computed(() => mode.value === 'staff' || canSubmit.value)
const canViewSettlementJournal = computed(
  () =>
    mode.value === 'staff' &&
    (permissions.value.includes('finance.manage') || permissions.value.includes('finance.gross.read')),
)
const journalPeriodValid = computed(
  () => settlementJournalPeriodSchema.safeParse({ p_from: journalFrom.value, p_to: journalTo.value }).success,
)

const workspaceTabs = computed<TabsItem[]>(() => {
  const list: TabsItem[] = [{ value: 'overview', slot: 'overview', label: 'Übersicht & Rechnungen' }]
  if (canAccessSubModules.value) {
    list.push({ value: 'expenses', slot: 'expenses', label: 'Auslagen' })
    list.push({
      value: 'reviews',
      slot: 'reviews',
      label: mode.value === 'staff' ? 'Offene Prüfungen' : 'Meine Klärungen',
    })
  } else if (reviewRequest.value !== undefined) {
    list.push({ value: 'reviews', slot: 'reviews', label: 'Offene Prüfungen' })
  }
  list.push({ value: 'timesheets', slot: 'timesheets', label: 'Stundennachweise' })
  if (canViewSettlementJournal.value) {
    list.push({ value: 'journal', slot: 'journal', label: 'Abrechnungsjournal' })
  }
  return list
})

const agingSummaries = computed(() => computeOverdueAgingAndDso(invoices.value, todayIso, 90))
const unbilledBacklog = computed(() => computeUnbilledBacklog(earnings.value))

const drilldownMonth = ref('')
const drilldownChips = computed<ActiveFilterChip[]>(() => {
  const chips: ActiveFilterChip[] = []
  if (drilldownMonth.value) chips.push({ key: 'month', label: `Fokus: ${drilldownMonth.value}` })
  if (fields.status) {
    const label =
      fields.status in financeStatuses
        ? financeStatuses[fields.status as keyof typeof financeStatuses]
        : fields.status
    chips.push({ key: 'status', label: `Status: ${label}` })
  }
  if (fields.currency) chips.push({ key: 'currency', label: `Währung: ${fields.currency}` })
  return chips
})

function onOverviewSelectMonth(month: string, currency: FinanceInvoice['currency']) {
  drilldownMonth.value = month
  fields.currency = currency
  void loadHistory()
}

function onOverviewSelectStatus(status: '' | 'paid' | 'approved', currency: FinanceInvoice['currency']) {
  fields.status = status
  fields.currency = currency
  void loadHistory()
}

function removeDrilldownChip(key: string) {
  if (key === 'month') drilldownMonth.value = ''
  if (key === 'status') fields.status = ''
  if (key === 'currency') fields.currency = ''
  void loadHistory()
}

function resetDrilldown() {
  drilldownMonth.value = ''
  fields.status = ''
  fields.currency = ''
  void loadHistory()
}

const topExportOptions = computed<FinanceExportOption[]>(() =>
  invoices.value.length ? ['datev', 'print'] : ['print'],
)

function onTopExportSelect(format: FinanceExportOption) {
  if (format === 'datev') exportInvoicesDatev()
  else if (format === 'print') printSummary()
}

function onTabChange(next: string | number) {
  if (
    next === 'overview' ||
    next === 'expenses' ||
    next === 'reviews' ||
    next === 'timesheets' ||
    next === 'journal'
  ) {
    activeTab.value = next
    if (next === 'journal' && !journalReport.value && !journalLoading.value) {
      void loadJournal()
    }
  }
}

async function loadJournal(force = false) {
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
  const userId = session.value.user.id
  const activeSession = session.value
  const activePerms = permissions.value
  try {
    const loader = () => {
      const ctx = {
        client: portal,
        session: activeSession,
        permissions: activePerms,
        signal: controller.signal,
      }
      const rpc: ScopedRpc = (method, ...args) => scopedRpc(ctx, method, ...args)
      return readJournal(rpc, parsed.data)
    }
    const cacheKey = portalDomainKey(userId, `finance:journal:${parsed.data.p_from}:${parsed.data.p_to}`)
    if (force) invalidateDomainQueries('finance:journal:')
    const report = force
      ? await loader()
      : await swrPortalQuery(
          cacheKey,
          60_000,
          loader,
          (fresh) => {
            if (!controller.signal.aborted) journalReport.value = fresh
          },
          controller.signal,
        )
    if (controller.signal.aborted) return
    journalReport.value = report
  } catch (error) {
    if (!controller.signal.aborted) journalError.value = financeError(error)
  } finally {
    if (!controller.signal.aborted) journalLoading.value = false
  }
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
  try {
    const { okCount, failedNumbers } = await saveLabelsBatch(ctx, mode.value, targets, labelsText, 4)
    if (ctrl.signal.aborted) return
    if (okCount > 0) {
      bulkMessage.value = `Schlagwörter für ${okCount} Rechnung(en) gespeichert.`
      invalidateDomainQueries('finance:')
    }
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
  const activeSession = session.value
  try {
    const cacheKey = portalDomainKey(activeSession.user.id, 'finance:dashboard_financial_summary')
    const parsed = await swrPortalQuery(
      cacheKey,
      60_000,
      async () => {
        const data = await sessionRequest(
          portal,
          activeSession,
          'dashboard_financial_summary',
          {},
          controller.signal,
        )
        return summarySchema.parse(data)
      },
      (fresh) => {
        if (!controller.signal.aborted) {
          summaryRows.value = fresh
          summaryLoaded.value = true
        }
      },
      controller.signal,
    )
    if (controller.signal.aborted) return
    summaryRows.value = parsed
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

watch(
  reviewRequest,
  (val) => {
    if (val !== undefined) activeTab.value = 'reviews'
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
  drilldownMonth.value = ''
  activeTab.value = reviewRequest.value !== undefined ? 'reviews' : 'overview'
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
    <UAlert v-if="saved" color="success" variant="soft" role="status" :title="saved" />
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
    <USlideover
      :open="!!reconciling"
      title="Auftrag abrechnen und abgleichen"
      :description="reconciling?.title"
      @update:open="!$event && closeReconciliation()"
    >
      <template #body>
        <FinanceReconciliation
          :report="reconciliationReport"
          :loading="reconciliationLoading"
          :failure="reconciliationError"
          @retry="reconciling && openReconciliation(reconciling)"
        />
      </template>
    </USlideover>
    <div class="flex flex-wrap items-center justify-between gap-2 print:hidden">
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          v-if="mode === 'personal'"
          color="primary"
          variant="soft"
          size="sm"
          icon="i-lucide-receipt-text"
          class="rounded-full ring-1 ring-inset ring-primary/25"
          @click="series = 'personal'"
        >
          Teil- und Schlussrechnungen
        </UButton>
      </div>
      <FinanceExportMenu :options="topExportOptions" @select="onTopExportSelect" />
    </div>
    <UTabs
      :model-value="activeTab"
      :items="workspaceTabs"
      aria-label="Finanzansicht"
      class="w-full min-w-0"
      :ui="{ content: 'space-y-5 pt-1' }"
      @update:model-value="onTabChange"
    >
      <template #overview>
        <template v-if="activeTab === 'overview'">
          <FinanceTotals
            :overview="overview"
            @select-month="onOverviewSelectMonth"
            @select-status="onOverviewSelectStatus"
          />
          <ActiveFilterChips
            :chips="drilldownChips"
            aria-label="Aktive Rechnungsfilter"
            @remove="removeDrilldownChip"
            @reset="resetDrilldown"
          />
          <div v-if="agingSummaries.length || unbilledBacklog.length" class="grid gap-4 lg:grid-cols-2">
            <UCard
              v-if="agingSummaries.length"
              :class="[portalCardClass({ accent: 'peach' }), 'rounded-2xl']"
              :ui="{ body: 'space-y-3 p-4' }"
            >
              <div class="flex flex-wrap items-center justify-between gap-2">
                <h3 class="font-display text-sm font-semibold tracking-tight">
                  Fälligkeiten &amp; DSO (geladene Rechnungen)
                </h3>
                <UBadge
                  v-if="agingSummaries[0]?.dsoDays !== null"
                  color="neutral"
                  variant="outline"
                  class="tabular-nums"
                >
                  DSO {{ agingSummaries[0]!.dsoDays }} Tage
                </UBadge>
              </div>
              <div v-for="aging in agingSummaries" :key="aging.currency" class="space-y-2 text-sm">
                <p class="text-xs font-medium text-muted-foreground tabular-nums">
                  {{ aging.currency }} · Offen {{ money(aging.openTotal, aging.currency) }} ({{
                    aging.openCount
                  }})
                  <template v-if="aging.overdueCount > 0">
                    · Überfällig {{ money(aging.overdueTotal, aging.currency) }} ({{ aging.overdueCount }})
                  </template>
                  <template v-if="aging.dsoDays !== null"> · DSO {{ aging.dsoDays }} T.</template>
                </p>
                <div class="grid gap-2 sm:grid-cols-2 xl:grid-cols-5">
                  <div
                    v-for="bucket in aging.buckets"
                    :key="bucket.key"
                    class="rounded-xl border border-hairline bg-surface-muted/40 px-2.5 py-2 tabular-nums"
                  >
                    <p class="text-[0.7rem] text-muted-foreground">{{ bucket.label }}</p>
                    <strong class="block text-xs font-semibold">{{
                      money(bucket.amount, aging.currency)
                    }}</strong>
                    <span class="text-[0.7rem] text-muted-foreground">{{ bucket.count }} Stk.</span>
                  </div>
                </div>
              </div>
            </UCard>
            <UCard
              v-if="unbilledBacklog.length"
              :class="[portalCardClass({ accent: 'lilac' }), 'rounded-2xl']"
              :ui="{ body: 'space-y-3 p-4' }"
            >
              <h3 class="font-display text-sm font-semibold tracking-tight">
                Noch nicht abgerechnete Honorare (Backlog)
              </h3>
              <div
                v-for="backlog in unbilledBacklog"
                :key="backlog.currency"
                class="grid gap-2 sm:grid-cols-3"
              >
                <FinanceKpi
                  :label="`Abrechenbar · ${backlog.currency}`"
                  :value="money(backlog.readyToBill, backlog.currency)"
                  :hint="`${backlog.readyCount} Einsatz/Einsätze`"
                  tone="mint"
                />
                <FinanceKpi
                  :label="`In Prüfung · ${backlog.currency}`"
                  :value="money(backlog.inReview, backlog.currency)"
                  :hint="`${backlog.inReviewCount} Einsatz/Einsätze`"
                  tone="yellow"
                />
                <FinanceKpi
                  :label="`Erwartet · ${backlog.currency}`"
                  :value="money(backlog.expected, backlog.currency)"
                  :hint="`${backlog.expectedCount} Einsatz/Einsätze`"
                  tone="blue"
                />
              </div>
            </UCard>
          </div>
          <PortalDisclosure
            label="Finanzkennzahlen auf einen Blick"
            trigger-class="text-sm font-semibold"
            content-class="grid gap-3 pt-3"
            @toggle="onSummaryToggle"
          >
            <AsyncState v-if="summaryLoading" state="loading" variant="grid" :count="3" />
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
          </PortalDisclosure>
          <UAlert
            v-if="confirmationBusy"
            color="info"
            variant="soft"
            role="status"
            title="Auftragsbestätigung wird geladen …"
          />
          <UAlert
            v-if="confirmationError"
            color="error"
            variant="soft"
            role="alert"
            :title="confirmationError"
          />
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
        </template>
      </template>
      <template #expenses>
        <FinanceExpenses
          v-if="activeTab === 'expenses' && canAccessSubModules"
          :key="mode"
          :mode="mode"
          embedded
        />
      </template>
      <template #reviews>
        <FinanceReviews
          v-if="activeTab === 'reviews' && (canAccessSubModules || reviewRequest !== undefined)"
          :mode="mode"
          :linked="reviewRequest"
          embedded
          @clear="switchMode(mode)"
        />
      </template>
      <template #timesheets>
        <FinanceTimesheets v-if="activeTab === 'timesheets'" :key="mode" :mode="mode" />
      </template>
      <template #journal>
        <FinanceSettlementJournalCard
          v-if="canViewSettlementJournal && activeTab === 'journal'"
          v-model:from="journalFrom"
          v-model:to="journalTo"
          v-model:search="journalSearch"
          :report="journalReport"
          :loading="journalLoading"
          :error="journalError"
          :period-valid="journalPeriodValid"
          @load="loadJournal(true)"
          @export="exportJournal"
        />
      </template>
    </UTabs>
  </div>
</template>
