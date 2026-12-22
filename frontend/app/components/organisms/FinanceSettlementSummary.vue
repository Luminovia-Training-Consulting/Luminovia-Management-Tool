<script setup lang="ts">
import ExportButton from '~/components/atoms/ExportButton.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import Button from '~/components/ui/Button.vue'
import { invoiceDate, money } from '~/lib/finance'
import type { CustomerCreditNote, CustomerSettlement, SettlementInvoice } from '~/lib/finance-ledger-schema'

defineProps<{
  invoice?: SettlementInvoice
  data: CustomerSettlement
  notes: CustomerCreditNote[]
  more: boolean
  manager: boolean
  showInvoicePdf: boolean
  busy: boolean
}>()

const emit = defineEmits<{
  invoicePdf: []
  notePdf: [note: CustomerCreditNote]
  loadMore: []
  openRegister: []
}>()

const statuses = {
  open: 'Offen',
  partially_paid: 'Teilbezahlt',
  settled: 'Ausgeglichen',
  fully_credited: 'Vollständig gutgeschrieben',
  refund_due: 'Erstattung fällig',
  refunded: 'Erstattet',
}

const totals = {
  original_total: 'Rechnungsbetrag',
  credit_total: 'Gutgeschrieben',
  net_total: 'Nach Gutschriften',
  received_total: 'Eingegangen',
  refunded_total: 'Erstattet',
  retained_total: 'Einbehalten',
  outstanding_total: 'Offen',
  refund_due_total: 'Erstattung fällig',
}
</script>

<template>
  <h3 class="font-semibold">
    {{ invoice?.organisation_name ?? invoice?.number }} · {{ statuses[data.status] }}
  </h3>
  <dl class="space-y-1">
    <div v-for="(label, key) in totals" :key="key" class="flex flex-wrap justify-between gap-2">
      <dt>{{ label }}</dt>
      <dd class="font-medium tabular-nums">{{ money(data[key], data.currency) }}</dd>
    </div>
  </dl>
  <template v-if="manager">
    <ExportButton v-if="showInvoicePdf" format="pdf" :disabled="busy" @click="emit('invoicePdf')"
      >Rechnung als PDF</ExportButton
    >
    <div class="space-y-2 border-t pt-3">
      <h3 class="font-semibold">Gutschriften</h3>
      <div v-for="note in notes" :key="note.id">
        <p>
          {{ note.reference }} · {{ invoiceDate(note.issued_on) }} · {{ money(note.amount, note.currency) }}
        </p>
        <p>{{ note.reason }}</p>
        <ExportButton format="pdf" variant="link" :disabled="busy" @click="emit('notePdf', note)"
          >Gutschrift als PDF</ExportButton
        >
      </div>
      <Button v-if="more" :disabled="busy" variant="outline" @click="emit('loadMore')"
        >Weitere Gutschriften</Button
      >
      <Button variant="outline" :disabled="busy" @click="emit('openRegister')">Gutschrift erfassen</Button>
    </div>
    <Disclosure label="Buchungsverlauf">
      <ul class="space-y-2 py-2">
        <li v-for="item in data.payments ?? invoice?.payments" :key="item.id">
          Zahlung {{ item.reverses_id || item.voided_at ? '(Storno)' : '' }} · {{ item.reference }} ·
          {{ money(item.amount, data.currency) }}
        </li>
        <li v-for="item in data.credit_applications" :key="item.id">
          Anrechnung {{ item.reverses_id ? '(Storno)' : '' }} · {{ item.reference }} ·
          {{ money(item.amount, data.currency) }} · {{ item.reason }}
        </li>
        <li v-for="item in data.refunds" :key="item.id">
          Erstattung {{ item.reverses_id ? '(Storno)' : '' }} · {{ item.reference }} ·
          {{ money(item.amount, data.currency) }}
        </li>
      </ul>
    </Disclosure>
  </template>
</template>
