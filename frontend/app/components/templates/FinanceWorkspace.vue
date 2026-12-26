<script setup lang="ts">
import { computed, defineAsyncComponent, ref, watch } from 'vue'
import type { TabsItem } from '@nuxt/ui'
import ActiveFilterChips from '~/components/molecules/ActiveFilterChips.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FinanceExportMenu, { type FinanceExportOption } from '~/components/molecules/FinanceExportMenu.vue'
import FinanceWorkspaceHeader from '~/components/molecules/FinanceWorkspaceHeader.vue'
import FinanceInvoiceList from '~/components/organisms/FinanceInvoiceList.vue'
import FinanceNavigation from '~/components/organisms/FinanceNavigation.vue'
import FinanceTotals from '~/components/organisms/FinanceTotals.vue'
import FinanceWorkspaceAgingCards from '~/components/organisms/FinanceWorkspaceAgingCards.vue'
import FinanceWorkspaceSummaryDisclosure from '~/components/organisms/FinanceWorkspaceSummaryDisclosure.vue'
import { useFinanceBulkAndDeletion } from '~/composables/finance/useFinanceBulkAndDeletion'
import { useFinanceDrilldown } from '~/composables/finance/useFinanceDrilldown'
import { useFinanceJournalAndSummary } from '~/composables/finance/useFinanceJournalAndSummary'
import { useFinanceWorkspace } from '~/composables/useFinanceWorkspace'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { computeOverdueAgingAndDso, computeUnbilledBacklog } from '~/lib/finance-analytics-metrics'
import { downloadDatevCsv } from '~/lib/finance-csv'
import { financeInvoicesToSeeds, skr04DatevRows, type FinanceEngineTab } from '~/lib/finance-engine'

const FinanceDocumentEngineDialog = defineAsyncComponent(
  () => import('~/components/templates/FinanceDocumentEngineDialog.vue'),
)
const FinanceEarnings = defineAsyncComponent(() => import('~/components/organisms/FinanceEarnings.vue'))
const FinanceSettlementJournalCard = defineAsyncComponent(
  () => import('~/components/organisms/FinanceSettlementJournalCard.vue'),
)
const FinanceReconciliation = defineAsyncComponent(
  () => import('~/components/organisms/FinanceReconciliation.vue'),
)
const FinanceActionPanel = defineAsyncComponent(() => import('~/components/templates/FinanceActionPanel.vue'))
const FinanceExpenses = defineAsyncComponent(() => import('~/components/templates/FinanceExpenses.vue'))
const FinanceReviews = defineAsyncComponent(() => import('~/components/templates/FinanceReviews.vue'))
const FinanceSeries = defineAsyncComponent(() => import('~/components/templates/FinanceSeries.vue'))
const FinanceTimesheets = defineAsyncComponent(() => import('~/components/templates/FinanceTimesheets.vue'))
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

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
  historyFailure,
  overview,
  todayIso,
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

const { session } = usePortalAuth()
let lastDefaultToday = todayIso.value
type FinanceTabId = 'overview' | 'expenses' | 'reviews' | 'timesheets' | 'journal'
const activeTab = ref<FinanceTabId>(reviewRequest.value !== undefined ? 'reviews' : 'overview')
const engineOpen = ref(false)
const engineTab = ref<FinanceEngineTab>('einvoice')
const canAccessSubModules = computed(() => mode.value === 'staff' || canSubmit.value)
const canViewSettlementJournal = computed(
  () =>
    mode.value === 'staff' &&
    (permissions.value.includes('finance.manage') || permissions.value.includes('finance.gross.read')),
)

const drilldown = useFinanceDrilldown({ todayIso: todayIso.value, mode, invoices, fields, loadHistory })
const journalSummary = useFinanceJournalAndSummary({
  todayIso: todayIso.value,
  mode,
  permissions,
  canViewSettlementJournal,
})
const bulk = useFinanceBulkAndDeletion({ mode, permissions, refresh })
const agingSummaries = computed(() =>
  computeOverdueAgingAndDso(drilldown.displayedInvoices.value, todayIso.value, 90),
)
const unbilledBacklog = computed(() => computeUnbilledBacklog(earnings.value))
const engineInvoices = computed(() => financeInvoicesToSeeds(drilldown.displayedInvoices.value))
const topExportOptions = computed<FinanceExportOption[]>(() =>
  drilldown.displayedInvoices.value.length
    ? ['datev', 'datev-skr04', 'einvoice', 'sepa', 'dunning', 'print']
    : ['einvoice', 'sepa', 'dunning', 'print'],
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
  if (canViewSettlementJournal.value)
    list.push({ value: 'journal', slot: 'journal', label: 'Abrechnungsjournal' })
  return list
})

async function runBulk(fn: () => Promise<void>, fallback: string) {
  try {
    await fn()
  } catch {
    if (!bulk.bulkError.value) bulk.bulkError.value = fallback
  }
}
const onBulkInvoiceReview = (
  t: Parameters<typeof bulk.handleBulkInvoiceReview>[0],
  s: Parameters<typeof bulk.handleBulkInvoiceReview>[1],
  n: string,
) =>
  runBulk(
    () => bulk.handleBulkInvoiceReview(t, s, n),
    'Sammelaktion konnte nicht abgeschlossen werden. Bitte erneut versuchen.',
  )
const onBulkInvoicePay = (t: Parameters<typeof bulk.handleBulkInvoicePay>[0], d: string, r: string) =>
  runBulk(
    () => bulk.handleBulkInvoicePay(t, d, r),
    'Sammelzahlung konnte nicht abgeschlossen werden. Bitte erneut versuchen.',
  )
const onBulkInvoiceLabels = (t: Parameters<typeof bulk.handleBulkInvoiceLabels>[0], l: string) =>
  runBulk(
    () => bulk.handleBulkInvoiceLabels(t, l),
    'Schlagwörter konnten nicht aktualisiert werden. Bitte erneut versuchen.',
  )

watch(todayIso, (next) => {
  if (
    journalSummary.journalTo.value === lastDefaultToday &&
    journalSummary.journalFrom.value === lastDefaultToday.slice(0, 8) + '01' &&
    !journalSummary.journalReport.value &&
    !journalSummary.journalLoading.value
  ) {
    journalSummary.journalFrom.value = next.slice(0, 8) + '01'
    journalSummary.journalTo.value = next
  }
  lastDefaultToday = next
})

function onTopExportSelect(format: FinanceExportOption) {
  if (format === 'datev') drilldown.exportInvoicesDatev()
  else if (format === 'datev-skr04' && drilldown.displayedInvoices.value.length)
    downloadDatevCsv(
      `luminovia-rechnungen-skr04-${todayIso.value}.csv`,
      skr04DatevRows(drilldown.displayedInvoices.value, mode.value === 'personal'),
      { description: 'Luminovia Rechnungen (SKR04)', chartOfAccounts: 'skr04' },
    )
  else if (format === 'einvoice' || format === 'sepa' || format === 'dunning') {
    engineTab.value = format
    engineOpen.value = true
  } else if (format === 'print') window.print()
}
function onTabChange(next: string | number) {
  const valid = ['overview', 'expenses', 'reviews', 'timesheets', 'journal'] as const
  if (!valid.includes(next as FinanceTabId)) return
  activeTab.value = next as FinanceTabId
  if (next === 'journal' && !journalSummary.journalReport.value && !journalSummary.journalLoading.value) {
    void journalSummary.loadJournal()
  }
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
watch(reviewRequest, (val) => val !== undefined && (activeTab.value = 'reviews'), { immediate: true })
watch([mode, () => session.value?.user.id, canViewSettlementJournal], ([nextMode], [prevMode]) => {
  if (nextMode !== prevMode) journalSummary.resetSummary()
  journalSummary.resetJournal()
  bulk.resetBulkFeedback()
  drilldown.resetDrilldownFlags()
  activeTab.value = reviewRequest.value !== undefined ? 'reviews' : 'overview'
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
          >Teil- und Schlussrechnungen</UButton
        >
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
            @select-month="drilldown.onOverviewSelectMonth"
            @select-status="drilldown.onOverviewSelectStatus"
          />
          <ActiveFilterChips
            :chips="drilldown.drilldownChips.value"
            aria-label="Aktive Rechnungsfilter"
            @remove="drilldown.removeDrilldownChip"
            @reset="drilldown.resetDrilldown"
          />
          <FinanceWorkspaceAgingCards :aging-summaries="agingSummaries" :unbilled-backlog="unbilledBacklog" />
          <FinanceWorkspaceSummaryDisclosure
            :loading="journalSummary.summaryLoading.value"
            :loaded="journalSummary.summaryLoaded.value"
            :error="journalSummary.summaryError.value"
            :rows="journalSummary.visibleSummaryRows.value"
            @toggle="journalSummary.onSummaryToggle"
            @retry="journalSummary.loadSummary"
          />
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
          <p
            v-if="(drilldown.drilldownMonth.value || drilldown.openSliceOnly.value) && cursor && !loading"
            class="text-xs text-muted"
            role="status"
          >
            Monats- und Offen-Filter gelten für die geladenen Rechnungen. Lade weitere Einträge, um ältere
            Monate einzubeziehen.
          </p>
          <div v-if="historyFailure" class="space-y-3">
            <AsyncState :state="historyFailure" @retry="loadHistory()" />
            <UButton
              v-if="linked !== undefined"
              color="neutral"
              variant="outline"
              class="rounded-full"
              @click="switchMode(mode)"
            >
              Alle Rechnungen anzeigen
            </UButton>
          </div>
          <FinanceInvoiceList
            v-else
            v-model:search="fields.search"
            v-model:status="fields.status"
            v-model:currency="fields.currency"
            :linked="linked !== undefined"
            :loading="loading"
            :invoices="drilldown.displayedInvoices.value"
            :cursor="cursor"
            :selected-invoice="selectedInvoice"
            :payments="payments"
            :payment-error="paymentError"
            :payment-loading="paymentLoading"
            :reversing="reversing"
            :reverse-error="reverseError"
            :staff="mode === 'staff'"
            :can-delete="mode === 'staff' && bulk.canDeleteInvoices.value"
            :bulk-busy="bulk.bulkBusy.value"
            :bulk-message="bulk.bulkMessage.value"
            :bulk-error="bulk.bulkError.value"
            @filter="loadHistory()"
            @show-all="switchMode(mode)"
            @reverse="reverse"
            @inspect="panel = $event"
            @payments="showPayments($event)"
            @retry-payments="showPayments($event, true)"
            @load-more="loadHistory(true)"
            @bulk-review="onBulkInvoiceReview"
            @bulk-pay="onBulkInvoicePay"
            @bulk-labels="onBulkInvoiceLabels"
            @bulk-delete="bulk.startBulkInvoiceDelete"
          />
        </template>
      </template>
      <template #expenses
        ><FinanceExpenses
          v-if="activeTab === 'expenses' && canAccessSubModules"
          :key="mode"
          :mode="mode"
          embedded
      /></template>
      <template #reviews
        ><FinanceReviews
          v-if="activeTab === 'reviews' && (canAccessSubModules || reviewRequest !== undefined)"
          :mode="mode"
          :linked="reviewRequest"
          embedded
          @clear="switchMode(mode)"
      /></template>
      <template #timesheets
        ><FinanceTimesheets v-if="activeTab === 'timesheets'" :key="mode" :mode="mode"
      /></template>
      <template #journal>
        <FinanceSettlementJournalCard
          v-if="canViewSettlementJournal && activeTab === 'journal'"
          v-model:from="journalSummary.journalFrom.value"
          v-model:to="journalSummary.journalTo.value"
          v-model:search="journalSummary.journalSearch.value"
          :report="journalSummary.journalReport.value"
          :loading="journalSummary.journalLoading.value"
          :error="journalSummary.journalError.value"
          :period-valid="journalSummary.journalPeriodValid.value"
          @load="journalSummary.loadJournal(true)"
          @export="journalSummary.exportJournal"
        />
      </template>
    </UTabs>
    <PermanentDeletionDialog
      v-if="bulk.deletionCtx.value && bulk.activeDeleteInvoice.value"
      :key="bulk.activeDeleteInvoice.value.id"
      :open="!!bulk.activeDeleteInvoice.value"
      :ctx="bulk.deletionCtx.value"
      kind="invoice"
      :target-id="bulk.activeDeleteInvoice.value.id"
      :target-label="
        bulk.invoiceDeleteQueue.value.length > 1
          ? `${bulk.invoiceDeleteDone.value + 1} / ${bulk.invoiceDeleteTotal.value}: ${bulk.activeDeleteInvoice.value.number}`
          : bulk.activeDeleteInvoice.value.number
      "
      :can-skip="bulk.invoiceDeleteQueue.value.length > 1"
      @update:open="bulk.onInvoiceDeleteOpen"
      @skip="bulk.skipInvoiceDelete"
      @deleted="bulk.onInvoiceDeleted"
    />
    <FinanceDocumentEngineDialog
      v-if="engineOpen"
      v-model:open="engineOpen"
      :initial-tab="engineTab"
      :invoices="engineInvoices"
    />
  </div>
</template>
