<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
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
</script>
<template>
  <Card class="space-y-2 break-words">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="min-w-0">
        <h3 class="font-semibold">{{ row.number }} · {{ statusLabel }}</h3>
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
      <Button v-else variant="outline" :disabled="busy" @click="emit('pdf', row)">Rechnung als PDF</Button>
    </div>
    <div class="flex flex-wrap gap-x-5 gap-y-1 text-sm tabular-nums">
      <span>Gesamt {{ money(row.recorded_total, row.currency) }}</span
      ><span>Bezahlt {{ money(row.paid_total, row.currency) }}</span
      ><strong>Offen {{ money(row.outstanding_total, row.currency) }}</strong>
    </div>
    <Button
      v-if="row.kind === 'customer_invoice' && !exportsOnly"
      variant="outline"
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
      <p v-for="payment in row.payments" :key="payment.id">
        {{ payment.reference }} ·
        {{ payment.voided_at ? 'Storniert' : payment.reverses_id ? 'Rückzahlung' : 'Zahlung' }} ·
        {{ money(payment.amount, payment.currency) }}
      </p>
    </Disclosure>
  </Card>
</template>
