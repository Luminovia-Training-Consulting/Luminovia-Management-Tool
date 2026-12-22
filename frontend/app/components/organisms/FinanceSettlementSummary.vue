<script setup lang="ts">
import ExportButton from '~/components/atoms/ExportButton.vue'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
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
function statusVariant(status: CustomerSettlement['status']) {
  if (status === 'settled' || status === 'refunded') return 'success'
  if (status === 'fully_credited') return 'info'
  if (status === 'partially_paid' || status === 'refund_due') return 'warning'
  return 'secondary'
}
</script>

<template>
  <Card accent="yellow" class="space-y-3 rounded-xl p-4">
    <div class="flex flex-wrap items-center gap-2">
      <h3 class="font-display font-semibold tracking-tight">
        {{ invoice?.organisation_name ?? invoice?.number }}
      </h3>
      <Badge :variant="statusVariant(data.status)">{{ statuses[data.status] }}</Badge>
    </div>
    <dl class="divide-y divide-hairline/60">
      <div v-for="(label, key) in totals" :key="key" class="flex flex-wrap justify-between gap-2 py-1.5">
        <dt class="text-muted-foreground">{{ label }}</dt>
        <dd class="font-medium tabular-nums">{{ money(data[key], data.currency) }}</dd>
      </div>
    </dl>
  </Card>
  <template v-if="manager">
    <ExportButton
      v-if="showInvoicePdf"
      format="pdf"
      class="rounded-full"
      :disabled="busy"
      @click="emit('invoicePdf')"
      >Rechnung als PDF</ExportButton
    >
    <div class="space-y-2 border-t border-hairline/80 pt-3">
      <h3 class="font-display font-semibold tracking-tight">Gutschriften</h3>
      <div
        v-for="note in notes"
        :key="note.id"
        class="space-y-1 rounded-xl border border-hairline bg-surface-muted/40 p-3"
      >
        <p class="font-medium tabular-nums">
          {{ note.reference }} · {{ invoiceDate(note.issued_on) }} · {{ money(note.amount, note.currency) }}
        </p>
        <p class="text-muted-foreground">{{ note.reason }}</p>
        <ExportButton
          format="pdf"
          variant="link"
          class="rounded-full px-0"
          :disabled="busy"
          @click="emit('notePdf', note)"
          >Gutschrift als PDF</ExportButton
        >
      </div>
      <div class="flex flex-wrap gap-2">
        <Button v-if="more" :disabled="busy" variant="tinted" shape="pill" @click="emit('loadMore')"
          >Weitere Gutschriften</Button
        >
        <Button variant="tinted" shape="pill" :disabled="busy" @click="emit('openRegister')"
          >Gutschrift erfassen</Button
        >
      </div>
    </div>
    <Disclosure label="Buchungsverlauf">
      <ul class="divide-y divide-hairline/80 py-2 tabular-nums">
        <li v-for="item in data.payments ?? invoice?.payments" :key="item.id" class="py-2">
          Zahlung {{ item.reverses_id || item.voided_at ? '(Storno)' : '' }} · {{ item.reference }} ·
          {{ money(item.amount, data.currency) }}
        </li>
        <li v-for="item in data.credit_applications" :key="item.id" class="py-2">
          Anrechnung {{ item.reverses_id ? '(Storno)' : '' }} · {{ item.reference }} ·
          {{ money(item.amount, data.currency) }} · {{ item.reason }}
        </li>
        <li v-for="item in data.refunds" :key="item.id" class="py-2">
          Erstattung {{ item.reverses_id ? '(Storno)' : '' }} · {{ item.reference }} ·
          {{ money(item.amount, data.currency) }}
        </li>
      </ul>
    </Disclosure>
  </template>
</template>
