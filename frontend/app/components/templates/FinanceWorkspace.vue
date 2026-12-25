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

const { session } = usePortalAuth()
const todayIso = new Date().toISOString().slice(0, 10)
type FinanceTabId = 'overview' | 'expenses' | 'reviews' | 'timesheets' | 'journal'
const activeTab = ref<FinanceTabId>(reviewRequest.value !== undefined ? 'reviews' : 'overview')
const canAccessSubModules = computed(() => mode.value === 'staff' || canSubmit.value)
const canViewSettlementJournal = computed(
  () =>
    mode.value === 'staff' &&
    (permissions.value.includes('finance.manage') || permissions.value.includes('finance.gross.read')),
)

const drilldown = useFinanceDrilldown({ todayIso, mode, invoices, fields, loadHistory })
const journalSummary = useFinanceJournalAndSummary({ todayIso, mode, permissions, canViewSettlementJournal })
const bulk = useFinanceBulkAndDeletion({ mode, permissions, refresh })
const agingSummaries = computed(() =>
  computeOverdueAgingAndDso(drilldown.displayedInvoices.value, todayIso, 90),
)
const unbilledBacklog = computed(() => computeUnbilledBacklog(earnings.value))
const topExportOptions = computed<FinanceExportOption[]>(() =>
  drilldown.displayedInvoices.value.length ? ['datev', 'print'] : ['print'],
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

function onTopExportSelect(format: FinanceExportOption) {
  if (format === 'datev') drilldown.exportInvoicesDatev()
  else if (format === 'print') window.print()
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
    if (next === 'journal' && !journalSummary.journalReport.value && !journalSummary.journalLoading.value) {
      void journalSummary.loadJournal()
    }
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
watch(
  reviewRequest,
  (val) => {
    if (val !== undefined) activeTab.value = 'reviews'
  },
  { immediate: true },
)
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
          <FinanceInvoiceList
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
            @bulk-review="bulk.handleBulkInvoiceReview"
            @bulk-pay="bulk.handleBulkInvoicePay"
            @bulk-labels="bulk.handleBulkInvoiceLabels"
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
  </div>
</template>
