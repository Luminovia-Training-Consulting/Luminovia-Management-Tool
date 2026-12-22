<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
import { Coins, ReceiptText } from 'lucide-vue-next'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FinanceWorkspaceHeader from '~/components/molecules/FinanceWorkspaceHeader.vue'
import PanelDrawer from '~/components/molecules/PanelDrawer.vue'
const FinanceEarnings = defineAsyncComponent(() => import('~/components/organisms/FinanceEarnings.vue'))
import FinanceInvoiceList from '~/components/organisms/FinanceInvoiceList.vue'
import FinanceNavigation from '~/components/organisms/FinanceNavigation.vue'
import FinanceReconciliation from '~/components/organisms/FinanceReconciliation.vue'
import FinanceTotals from '~/components/organisms/FinanceTotals.vue'
import FinanceActionPanel from '~/components/templates/FinanceActionPanel.vue'
import FinanceExpenses from '~/components/templates/FinanceExpenses.vue'
import FinanceReviews from '~/components/templates/FinanceReviews.vue'
import FinanceSeries from '~/components/templates/FinanceSeries.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import { useFinanceWorkspace } from '~/composables/useFinanceWorkspace'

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
    <FinanceTotals :overview="overview" />
    <div class="flex flex-wrap items-start gap-2 [&>section:has(h2)]:basis-full">
      <Button v-if="mode === 'personal'" variant="tinted" shape="pill" @click="series = 'personal'"
        ><ReceiptText aria-hidden="true" />Teil- und Schlussrechnungen</Button
      >
      <FinanceExpenses v-if="mode === 'staff' || canSubmit" :key="mode" :mode="mode" />
      <FinanceReviews
        v-if="mode === 'staff' || canSubmit"
        :mode="mode"
        :linked="reviewRequest"
        @clear="switchMode(mode)"
      />
      <Button v-if="!earningsOpen" variant="tinted" shape="pill" @click="loadEarnings()"
        ><Coins aria-hidden="true" />Honorare anzeigen</Button
      >
    </div>
    <Alert v-if="confirmationBusy" tone="info">Auftragsbestätigung wird geladen …</Alert>
    <Alert v-if="confirmationError" tone="destructive">{{ confirmationError }}</Alert>
    <FinanceEarnings
      v-if="earningsOpen"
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
      @filter="loadHistory()"
      @show-all="switchMode(mode)"
      @reverse="reverse"
      @inspect="panel = $event"
      @payments="showPayments($event)"
      @retry-payments="showPayments($event, true)"
      @load-more="loadHistory(true)"
    />
  </div>
</template>
