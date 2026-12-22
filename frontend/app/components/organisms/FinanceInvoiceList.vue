<script setup lang="ts">
import AsyncState from '~/components/molecules/AsyncState.vue'
import FinanceInvoiceRow from '~/components/molecules/FinanceInvoiceRow.vue'
import FinanceLedgerFilters from '~/components/molecules/FinanceLedgerFilters.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import type { FinanceCursor, FinanceError, FinanceInvoice } from '~/lib/finance'
import type { Payment } from '~/lib/finance-details'

defineProps<{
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
}>()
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
    <ul class="divide-y">
      <FinanceInvoiceRow
        v-for="item in invoices"
        :key="item.id"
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
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="!invoices.length" state="empty" message="Keine passenden Rechnungen." />
    <footer v-else-if="cursor" class="flex justify-center border-t p-3">
      <Button variant="outline" @click="emit('loadMore')">Weitere Rechnungen laden</Button>
    </footer>
  </Card>
</template>
