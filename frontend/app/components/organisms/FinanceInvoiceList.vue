<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import ExportButton from '~/components/atoms/ExportButton.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FinanceInvoiceRow from '~/components/molecules/FinanceInvoiceRow.vue'
import FinanceLedgerFilters from '~/components/molecules/FinanceLedgerFilters.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { downloadCsv } from '~/lib/csv-export'
import { financeStatuses, type FinanceCursor, type FinanceError, type FinanceInvoice } from '~/lib/finance'
import type { Payment } from '~/lib/finance-details'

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
  bulkReview: [invoices: FinanceInvoice[], status: 'approved' | 'rejected', note: string]
}>()

const selectedIds = shallowRef<string[]>([])
const selectedSet = computed(() => new Set(selectedIds.value))
const dialogOpen = ref(false)
const dialogStatus = ref<'approved' | 'rejected'>('approved')
const dialogNote = ref('')

function isReviewable(invoice: FinanceInvoice): boolean {
  return (
    props.staff &&
    invoice.status !== 'paid' &&
    invoice.paid_amount === 0 &&
    Boolean(invoice.document_version_id)
  )
}

const reviewableInvoices = computed(() => props.invoices.filter(isReviewable))
const selectedInvoices = computed(() =>
  reviewableInvoices.value.filter((invoice) => selectedSet.value.has(invoice.id)),
)
const canConfirmBulk = computed(
  () =>
    selectedInvoices.value.length > 0 &&
    !props.bulkBusy &&
    (dialogStatus.value === 'approved' || dialogNote.value.trim().length > 0),
)

watch(
  () => props.invoices,
  (next) => {
    const validIds = new Set(next.filter(isReviewable).map((invoice) => invoice.id))
    selectedIds.value = selectedIds.value.filter((id) => validIds.has(id))
  },
)

function toggleSelection(id: string, checked: boolean) {
  const next = new Set(selectedIds.value)
  if (checked) next.add(id)
  else next.delete(id)
  selectedIds.value = [...next]
}

function selectAllReviewable() {
  selectedIds.value = reviewableInvoices.value.map((invoice) => invoice.id)
}

function clearSelection() {
  selectedIds.value = []
}

function openBulkDialog(nextStatus: 'approved' | 'rejected') {
  if (!selectedInvoices.value.length || props.bulkBusy) return
  dialogStatus.value = nextStatus
  dialogNote.value = ''
  dialogOpen.value = true
}

function confirmBulkReview() {
  if (!canConfirmBulk.value) return
  emit('bulkReview', [...selectedInvoices.value], dialogStatus.value, dialogNote.value.trim())
  dialogOpen.value = false
}

function exportInvoicesCsv() {
  if (!props.invoices.length) return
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
      'Notiz',
      'Schlagwörter',
    ],
    props.invoices.map((item) => [
      item.number,
      financeStatuses[item.status],
      item.user_name,
      item.issued_on,
      item.due_on,
      item.currency,
      item.total_amount,
      item.paid_amount,
      item.note ?? '',
      item.labels?.join(', ') ?? '',
    ]),
  )
}
</script>
<template>
  <Card accent="yellow" class="overflow-hidden rounded-2xl p-0">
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
      class="flex flex-wrap items-center justify-between gap-2 border-b border-hairline/80 bg-surface-muted/35 px-4 py-2.5 text-sm"
    >
      <div v-if="staff && reviewableInvoices.length" class="flex flex-wrap items-center gap-2">
        <Badge variant="outline" class="tabular-nums">{{ selectedInvoices.length }} ausgewählt</Badge>
        <Button size="sm" variant="outline" shape="pill" :disabled="bulkBusy" @click="selectAllReviewable">
          Alle prüfbaren auswählen ({{ reviewableInvoices.length }})
        </Button>
        <Button
          v-if="selectedInvoices.length"
          size="sm"
          variant="ghost"
          shape="pill"
          :disabled="bulkBusy"
          @click="clearSelection"
        >
          Auswahl aufheben
        </Button>
        <Button
          v-if="selectedInvoices.length"
          size="sm"
          shape="pill"
          :disabled="bulkBusy"
          @click="openBulkDialog('approved')"
        >
          Freigeben ({{ selectedInvoices.length }})
        </Button>
        <Button
          v-if="selectedInvoices.length"
          size="sm"
          variant="destructive"
          shape="pill"
          :disabled="bulkBusy"
          @click="openBulkDialog('rejected')"
        >
          Ablehnen ({{ selectedInvoices.length }})
        </Button>
      </div>
      <div v-else />
      <ExportButton format="csv" :disabled="!invoices.length" @click="exportInvoicesCsv">
        CSV exportieren
      </ExportButton>
    </div>
    <Alert v-if="bulkMessage" tone="success" class="m-3">{{ bulkMessage }}</Alert>
    <Alert v-if="bulkError" tone="destructive" class="m-3">{{ bulkError }}</Alert>
    <ul class="divide-y">
      <template v-for="item in invoices" :key="item.id">
        <li v-if="staff" class="flex items-start gap-2 ps-4">
          <div class="pt-4">
            <Checkbox
              v-if="isReviewable(item)"
              :model-value="selectedSet.has(item.id)"
              :disabled="bulkBusy"
              :aria-label="'Rechnung ' + item.number + ' auswählen'"
              @update:model-value="toggleSelection(item.id, $event)"
            />
          </div>
          <ul class="m-0 min-w-0 flex-1 list-none p-0">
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
        </li>
        <FinanceInvoiceRow
          v-else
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
      </template>
    </ul>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="!invoices.length" state="empty" message="Keine passenden Rechnungen." />
    <InfiniteSentinel v-else-if="cursor" @visible="emit('loadMore')" />

    <Dialog
      :open="dialogOpen"
      :title="dialogStatus === 'approved' ? 'Rechnungen freigeben' : 'Rechnungen ablehnen'"
      :description="`${selectedInvoices.length} ausgewählte Rechnungen`"
      @update:open="!bulkBusy && (dialogOpen = $event)"
    >
      <div class="grid gap-3 text-sm">
        <label class="grid gap-1 font-medium">
          {{ dialogStatus === 'rejected' ? 'Begründung (erforderlich)' : 'Prüfvermerk (optional)' }}
          <Textarea v-model="dialogNote" maxlength="2000" :required="dialogStatus === 'rejected'" />
        </label>
      </div>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" shape="pill" :disabled="bulkBusy" @click="dialogOpen = false">
            Abbrechen
          </Button>
          <Button
            :variant="dialogStatus === 'rejected' ? 'destructive' : 'default'"
            shape="pill"
            :disabled="!canConfirmBulk"
            @click="confirmBulkReview"
          >
            {{ dialogStatus === 'approved' ? 'Jetzt freigeben' : 'Jetzt ablehnen' }}
          </Button>
        </div>
      </template>
    </Dialog>
  </Card>
</template>
