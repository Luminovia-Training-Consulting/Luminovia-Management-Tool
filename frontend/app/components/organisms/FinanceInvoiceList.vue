<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import BulkSelectionBar from '~/components/molecules/BulkSelectionBar.vue'
import FinanceExportMenu, { type FinanceExportOption } from '~/components/molecules/FinanceExportMenu.vue'
import FinanceInvoiceRow from '~/components/molecules/FinanceInvoiceRow.vue'
import FinanceLedgerFilters from '~/components/molecules/FinanceLedgerFilters.vue'
import { useSelection } from '~/composables/useSelection'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import {
  financeStatuses,
  money,
  type FinanceCursor,
  type FinanceError,
  type FinanceInvoice,
} from '~/lib/finance'
import { accountingAmount, accountingCents } from '~/lib/finance-ledger-schema'
import type { Payment } from '~/lib/finance-details'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{
  linked: boolean
  loading: boolean
  invoices: FinanceInvoice[]
  cursor: FinanceCursor | null
  selectedInvoice: string
  payments: Payment[]
  paymentError?: FinanceError
  paymentLoading: boolean
  reversing: boolean
  reverseError: boolean
  staff: boolean
  canDelete?: boolean
  bulkBusy?: boolean
  bulkMessage?: string
  bulkError?: string
}>()
const search = defineModel<string>('search', { required: true })
const status = defineModel<string>('status', { required: true })
const currency = defineModel<string>('currency', { required: true })
const emit = defineEmits<{
  filter: []
  showAll: []
  reverse: [invoice: FinanceInvoice, payment: Payment, reason: string]
  inspect: [id: string]
  payments: [invoice: FinanceInvoice]
  retryPayments: [invoice: FinanceInvoice]
  loadMore: []
  bulkReview: [invoices: FinanceInvoice[], status: 'approved' | 'rejected' | 'cancelled', note: string]
  bulkPay: [invoices: FinanceInvoice[], paidAt: string, reference: string]
  bulkLabels: [invoices: FinanceInvoice[], labels: string]
  bulkDelete: [invoices: FinanceInvoice[]]
}>()

const selection = useSelection()
const shiftPressed = ref(false)
const selectedSet = computed(() => selection.selectedSet.value)
const dialogOpen = ref(false)
const dialogStatus = ref<'approved' | 'rejected' | 'cancelled'>('approved')
const dialogNote = ref('')
const payDialogOpen = ref(false)
const payAt = ref(new Date().toISOString().slice(0, 16))
const payReference = ref('')
const labelDialogOpen = ref(false)
const labelText = ref('')

function isReviewable(invoice: FinanceInvoice): boolean {
  return (
    props.staff &&
    invoice.status !== 'paid' &&
    invoice.status !== 'approved' &&
    invoice.status !== 'rejected' &&
    invoice.status !== 'cancelled' &&
    invoice.paid_amount === 0 &&
    Boolean(invoice.document_version_id)
  )
}

function isCancellable(invoice: FinanceInvoice): boolean {
  return (
    props.staff &&
    invoice.status !== 'paid' &&
    invoice.status !== 'cancelled' &&
    invoice.paid_amount === 0 &&
    Boolean(invoice.document_version_id)
  )
}

function isPayable(invoice: FinanceInvoice): boolean {
  return (
    props.staff &&
    invoice.status === 'approved' &&
    accountingCents(invoice.total_amount.toFixed(2)) - accountingCents(invoice.paid_amount.toFixed(2)) > 0n &&
    Boolean(invoice.document_version_id)
  )
}

const selectedAllInvoices = computed(() =>
  props.invoices.filter((invoice) => selectedSet.value.has(invoice.id)),
)
const selectedReviewableInvoices = computed(() => selectedAllInvoices.value.filter(isReviewable))
const selectedCancellableInvoices = computed(() => selectedAllInvoices.value.filter(isCancellable))
const selectedPayableInvoices = computed(() => selectedAllInvoices.value.filter(isPayable))
const selectedCurrencyTotals = computed(() => {
  const byCurrency = new Map<FinanceInvoice['currency'], { total: bigint; paid: bigint; open: bigint }>()
  for (const invoice of selectedAllInvoices.value) {
    const entry = byCurrency.get(invoice.currency) ?? { total: 0n, paid: 0n, open: 0n }
    const total = accountingCents(invoice.total_amount.toFixed(2))
    const paid = accountingCents(invoice.paid_amount.toFixed(2))
    const open = total > paid ? total - paid : 0n
    byCurrency.set(invoice.currency, {
      total: entry.total + total,
      paid: entry.paid + paid,
      open: entry.open + open,
    })
  }
  return [...byCurrency.entries()].map(([curr, sums]) => ({
    currency: curr,
    total: accountingAmount(sums.total),
    paid: accountingAmount(sums.paid),
    open: accountingAmount(sums.open),
  }))
})
const dialogTargets = computed(() =>
  dialogStatus.value === 'cancelled' ? selectedCancellableInvoices.value : selectedReviewableInvoices.value,
)
const canConfirmBulk = computed(
  () =>
    dialogTargets.value.length > 0 &&
    !props.bulkBusy &&
    (dialogStatus.value === 'approved' || dialogNote.value.trim().length > 0),
)
const canConfirmBulkPay = computed(
  () => selectedPayableInvoices.value.length > 0 && !props.bulkBusy && Boolean(payAt.value),
)
const canConfirmBulkLabels = computed(() => selectedAllInvoices.value.length > 0 && !props.bulkBusy)

const invoiceIds = computed(() => props.invoices.map((invoice) => invoice.id))

watch(
  () => props.invoices,
  (next) => {
    const validIds = new Set(next.map((invoice) => invoice.id))
    const pruned = selection.selected.value.filter((id) => validIds.has(id))
    if (pruned.length !== selection.count.value) selection.setAll(pruned)
  },
)

function toggleSelection(id: string, checked: boolean) {
  const withShift = shiftPressed.value
  shiftPressed.value = false
  selection.toggle(id, { checked, shiftKey: withShift, orderedIds: invoiceIds.value })
}

function selectAllLoaded() {
  selection.setAll(invoiceIds.value)
}

function clearSelection() {
  selection.clear()
}

function openBulkDialog(nextStatus: 'approved' | 'rejected' | 'cancelled') {
  const targets =
    nextStatus === 'cancelled' ? selectedCancellableInvoices.value : selectedReviewableInvoices.value
  if (!targets.length || props.bulkBusy) return
  dialogStatus.value = nextStatus
  dialogNote.value = ''
  dialogOpen.value = true
}

function confirmBulkReview() {
  if (!canConfirmBulk.value) return
  emit('bulkReview', [...dialogTargets.value], dialogStatus.value, dialogNote.value.trim())
  dialogOpen.value = false
}

function openBulkPayDialog() {
  if (!selectedPayableInvoices.value.length || props.bulkBusy) return
  const now = new Date()
  payAt.value = new Date(now.getTime() - now.getTimezoneOffset() * 60000).toISOString().slice(0, 16)
  payReference.value = ''
  payDialogOpen.value = true
}

function confirmBulkPay() {
  if (!canConfirmBulkPay.value) return
  emit('bulkPay', [...selectedPayableInvoices.value], payAt.value, payReference.value.trim())
  payDialogOpen.value = false
}

function openBulkLabelsDialog() {
  if (!selectedAllInvoices.value.length || props.bulkBusy) return
  labelText.value = ''
  labelDialogOpen.value = true
}

function confirmBulkLabels() {
  if (!canConfirmBulkLabels.value) return
  emit('bulkLabels', [...selectedAllInvoices.value], labelText.value.trim())
  labelDialogOpen.value = false
}

function exportInvoicesCsv() {
  const targets = selectedAllInvoices.value.length ? selectedAllInvoices.value : props.invoices
  if (!targets.length) return
  downloadCsv(
    'luminovia-rechnungen.csv',
    [
      'Rechnungsnummer',
      'Status',
      'Lehrkraft',
      'Ausgestellt',
      'Fällig',
      'Währung',
      'Betrag',
      'Bezahlt',
      'Offen',
      'Notiz',
      'Schlagwörter',
    ],
    targets.map((item) => {
      const total = accountingCents(item.total_amount.toFixed(2))
      const paid = accountingCents(item.paid_amount.toFixed(2))
      return [
        item.number,
        financeStatuses[item.status],
        item.user_name,
        item.issued_on,
        item.due_on,
        item.currency,
        accountingAmount(total),
        accountingAmount(paid),
        accountingAmount(total > paid ? total - paid : 0n),
        item.note ?? '',
        item.labels?.join(', ') ?? '',
      ]
    }),
  )
}

function exportInvoicesJson() {
  const targets = selectedAllInvoices.value.length ? selectedAllInvoices.value : props.invoices
  if (!targets.length) return
  saveBlob(
    new Blob([JSON.stringify(targets, null, 2)], { type: 'application/json;charset=utf-8' }),
    'luminovia-rechnungen.json',
  )
}
function onExportSelect(format: FinanceExportOption) {
  if (format === 'csv') exportInvoicesCsv()
  else if (format === 'json') exportInvoicesJson()
}
</script>
<template>
  <UCard :class="[portalCardClass({ accent: 'yellow' }), 'overflow-hidden']" :ui="{ body: 'p-0' }">
    <FinanceLedgerFilters
      v-model:search="search"
      v-model:status="status"
      v-model:currency="currency"
      :linked="linked"
      :loading="loading"
      @filter="emit('filter')"
      @show-all="emit('showAll')"
    />
    <div
      class="flex flex-wrap items-center justify-between gap-2 border-b border-hairline/80 bg-surface-muted/35 px-4 py-2 text-sm"
    >
      <UCheckbox
        v-if="invoices.length"
        :label="'Alle auswählen (' + invoices.length + ')'"
        :model-value="invoices.length > 0 && selectedAllInvoices.length === invoices.length"
        :disabled="bulkBusy"
        @update:model-value="$event === true ? selectAllLoaded() : clearSelection()"
      />
      <div v-else />
      <FinanceExportMenu
        :options="['csv', 'json']"
        :label="selectedAllInvoices.length ? `Exportieren (${selectedAllInvoices.length})` : 'Exportieren'"
        :disabled="!invoices.length"
        @select="onExportSelect"
      />
    </div>
    <BulkSelectionBar
      :count="selectedAllInvoices.length"
      :total="invoices.length"
      :busy="bulkBusy"
      class="mx-3 mt-2"
      @select-all="selectAllLoaded"
      @clear="clearSelection"
    >
      <template v-if="selectedCurrencyTotals.length">
        <UBadge
          v-for="sum in selectedCurrencyTotals"
          :key="sum.currency"
          color="neutral"
          variant="outline"
          class="tabular-nums"
        >
          {{ sum.currency }} · Gesamt {{ money(sum.total, sum.currency) }} · Bezahlt
          {{ money(sum.paid, sum.currency) }} · Offen {{ money(sum.open, sum.currency) }}
        </UBadge>
      </template>
      <template #actions>
        <UButton
          v-if="staff && selectedReviewableInvoices.length"
          size="sm"
          class="rounded-full"
          :disabled="bulkBusy"
          @click="openBulkDialog('approved')"
        >
          Freigeben ({{ selectedReviewableInvoices.length }})
        </UButton>
        <UButton
          v-if="staff && selectedReviewableInvoices.length"
          size="sm"
          color="error"
          variant="solid"
          class="rounded-full"
          :disabled="bulkBusy"
          @click="openBulkDialog('rejected')"
        >
          Ablehnen ({{ selectedReviewableInvoices.length }})
        </UButton>
        <UButton
          v-if="staff && selectedCancellableInvoices.length"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="bulkBusy"
          @click="openBulkDialog('cancelled')"
        >
          Stornieren ({{ selectedCancellableInvoices.length }})
        </UButton>
        <UButton
          v-if="staff && selectedAllInvoices.length"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="bulkBusy"
          @click="openBulkLabelsDialog"
        >
          Schlagwörter ({{ selectedAllInvoices.length }})
        </UButton>
        <UButton
          v-if="staff && selectedPayableInvoices.length"
          size="sm"
          color="primary"
          variant="soft"
          class="rounded-full"
          :disabled="bulkBusy"
          @click="openBulkPayDialog"
        >
          Als bezahlt markieren ({{ selectedPayableInvoices.length }})
        </UButton>
        <UButton
          v-if="staff && canDelete && selectedAllInvoices.length"
          size="sm"
          color="error"
          variant="outline"
          class="rounded-full"
          icon="i-lucide-trash-2"
          :disabled="bulkBusy"
          @click="emit('bulkDelete', [...selectedAllInvoices])"
        >
          Endgültig löschen ({{ selectedAllInvoices.length }})
        </UButton>
      </template>
    </BulkSelectionBar>
    <UAlert v-if="bulkMessage" color="success" variant="subtle" class="m-3" :description="bulkMessage" />
    <UAlert
      v-if="bulkError"
      color="error"
      variant="subtle"
      role="alert"
      class="m-3"
      :description="bulkError"
    />
    <div class="divide-y" role="list">
      <div v-for="item in invoices" :key="item.id" role="listitem" class="flex items-start gap-2 ps-4">
        <div class="pt-4" @pointerdown.capture="shiftPressed = $event.shiftKey">
          <UCheckbox
            :model-value="selectedSet.has(item.id)"
            :disabled="bulkBusy"
            :aria-label="'Rechnung ' + item.number + ' auswählen'"
            @update:model-value="toggleSelection(item.id, $event === true)"
          />
        </div>
        <ul role="presentation" class="m-0 min-w-0 flex-1 list-none p-0">
          <FinanceInvoiceRow
            :invoice="item"
            :open="selectedInvoice === item.id"
            :payments="payments"
            :failure="paymentError"
            :loading="paymentLoading"
            :reversing="reversing"
            :reverse-error="reverseError"
            :staff="staff"
            @reverse="(payment, reason) => emit('reverse', item, payment, reason)"
            @inspect="emit('inspect', item.id)"
            @payments="emit('payments', item)"
            @retry="emit('retryPayments', item)"
          />
        </ul>
      </div>
    </div>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="!invoices.length" state="empty" message="Keine passenden Rechnungen." />
    <InfiniteSentinel v-else-if="cursor" @visible="emit('loadMore')" />

    <UModal
      :open="dialogOpen"
      :dismissible="!bulkBusy"
      :close="!bulkBusy"
      :title="
        dialogStatus === 'approved'
          ? 'Rechnungen freigeben'
          : dialogStatus === 'cancelled'
            ? 'Rechnungen stornieren'
            : 'Rechnungen ablehnen'
      "
      :description="`${dialogTargets.length} ausgewählte Rechnungen`"
      @update:open="!bulkBusy && (dialogOpen = $event)"
    >
      <template #body>
        <div class="grid gap-3 text-sm">
          <label class="grid gap-1 font-medium">
            {{ dialogStatus === 'approved' ? 'Prüfvermerk (optional)' : 'Begründung (erforderlich)' }}
            <UTextarea v-model="dialogNote" maxlength="2000" :required="dialogStatus !== 'approved'" />
          </label>
        </div>
      </template>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <UButton
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="bulkBusy"
            @click="dialogOpen = false"
          >
            Abbrechen
          </UButton>
          <UButton
            :color="dialogStatus === 'approved' ? 'primary' : 'error'"
            class="rounded-full"
            :disabled="!canConfirmBulk"
            @click="confirmBulkReview"
          >
            {{
              dialogStatus === 'approved'
                ? 'Jetzt freigeben'
                : dialogStatus === 'cancelled'
                  ? 'Jetzt stornieren'
                  : 'Jetzt ablehnen'
            }}
          </UButton>
        </div>
      </template>
    </UModal>

    <UModal
      :open="labelDialogOpen"
      :dismissible="!bulkBusy"
      :close="!bulkBusy"
      title="Schlagwörter setzen"
      :description="`${selectedAllInvoices.length} ausgewählte Rechnungen (kommagetrennt, ersetzt vorhandene Schlagwörter)`"
      @update:open="!bulkBusy && (labelDialogOpen = $event)"
    >
      <template #body>
        <div class="grid gap-3 text-sm">
          <label class="grid gap-1 font-medium">
            Schlagwörter
            <UInput
              v-model="labelText"
              maxlength="400"
              placeholder="z. B. Q4, geprüft, Sammelzahlung"
              :disabled="bulkBusy"
            />
          </label>
        </div>
      </template>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <UButton
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="bulkBusy"
            @click="labelDialogOpen = false"
          >
            Abbrechen
          </UButton>
          <UButton class="rounded-full" :disabled="!canConfirmBulkLabels" @click="confirmBulkLabels">
            Speichern
          </UButton>
        </div>
      </template>
    </UModal>

    <UModal
      :open="payDialogOpen"
      :dismissible="!bulkBusy"
      :close="!bulkBusy"
      title="Ausgewählte Rechnungen als bezahlt markieren"
      :description="`${selectedPayableInvoices.length} freigegebene Rechnung(en) werden mit ihrem offenen Restbetrag verbucht.`"
      @update:open="!bulkBusy && (payDialogOpen = $event)"
    >
      <template #body>
        <div class="grid gap-3 text-sm">
          <label class="grid gap-1 font-medium">
            Zahlungszeitpunkt
            <UInput v-model="payAt" type="datetime-local" required :disabled="bulkBusy" />
          </label>
          <label class="grid gap-1 font-medium">
            Zahlungsreferenz (optional)
            <UInput v-model="payReference" maxlength="200" :disabled="bulkBusy" />
          </label>
        </div>
      </template>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <UButton
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="bulkBusy"
            @click="payDialogOpen = false"
          >
            Abbrechen
          </UButton>
          <UButton class="rounded-full" :disabled="!canConfirmBulkPay" @click="confirmBulkPay">
            Zahlungen verbuchen
          </UButton>
        </div>
      </template>
    </UModal>
  </UCard>
</template>
