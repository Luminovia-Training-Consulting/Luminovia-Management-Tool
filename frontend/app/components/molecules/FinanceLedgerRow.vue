<script setup lang="ts">
import ExportButton from '~/components/atoms/ExportButton.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import { invoiceDate, money } from '~/lib/finance'
import type { LedgerRow } from '~/lib/finance-ledger-schema'

defineProps<{
  row: LedgerRow
  statusLabel: string
  exportsOnly: boolean
  selected: boolean
  selectionFull: boolean
  busy: boolean
}>()
const emit = defineEmits<{
  toggle: [id: string]
  pdf: [row: LedgerRow]
  inspect: [row: LedgerRow]
}>()
function statusVariant(status: LedgerRow['status']) {
  if (status === 'paid') return 'success'
  if (status === 'rejected' || status === 'cancelled') return 'destructive'
  if (status === 'approved' || status === 'registered') return 'info'
  return 'warning'
}
</script>
<template>
  <Card class="space-y-2 break-words">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="min-w-0 space-y-1">
        <div class="flex flex-wrap items-center gap-2">
          <h3 class="font-semibold">{{ row.number }}</h3>
          <Badge :variant="statusVariant(row.status)">{{ statusLabel }}</Badge>
        </div>
        <p class="text-sm text-muted-foreground">
          {{ row.organisation_name }} · {{ invoiceDate(row.issued_on) }} · Fällig
          {{ invoiceDate(row.due_on) }}
        </p>
      </div>
      <Button
        v-if="exportsOnly"
        :variant="selected ? 'default' : 'outline'"
        :aria-pressed="selected"
        :disabled="busy || (!selected && selectionFull)"
        @click="emit('toggle', row.id)"
        >{{ selected ? 'Ausgewählt' : 'Auswählen' }}</Button
      >
      <ExportButton v-else format="pdf" :disabled="busy" @click="emit('pdf', row)"
        >Rechnung als PDF</ExportButton
      >
    </div>
    <div class="flex flex-wrap gap-x-5 gap-y-1 text-sm tabular-nums">
      <span>Gesamt {{ money(row.recorded_total, row.currency) }}</span
      ><span>Bezahlt {{ money(row.paid_total, row.currency) }}</span
      ><strong>Offen {{ money(row.outstanding_total, row.currency) }}</strong>
    </div>
    <Button
      v-if="row.kind === 'customer_invoice' && !exportsOnly"
      variant="outline"
      size="sm"
      :disabled="busy"
      @click="emit('inspect', row)"
      >Abrechnung ansehen</Button
    >
    <Disclosure
      v-if="row.assignments.length || row.payments.length"
      trigger-class="text-sm"
      label="Aufträge und Zahlungen"
    >
      <p v-for="(job, index) in row.assignments" :key="index">{{ job.title }} · {{ job.customer_name }}</p>
      <div v-for="payment in row.payments" :key="payment.id" class="flex flex-wrap items-center gap-2 py-1">
        <span>{{ payment.reference }}</span>
        <Badge :variant="payment.voided_at ? 'destructive' : payment.reverses_id ? 'warning' : 'success'">{{
          payment.voided_at ? 'Storniert' : payment.reverses_id ? 'Rückzahlung' : 'Zahlung'
        }}</Badge>
        <span class="tabular-nums">{{ money(payment.amount, payment.currency) }}</span>
      </div>
    </Disclosure>
  </Card>
</template>
