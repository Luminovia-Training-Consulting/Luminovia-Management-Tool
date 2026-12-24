<script setup lang="ts">
import { onScopeDispose, ref } from 'vue'
import { Check, Copy } from 'lucide-vue-next'
import ExportButton from '~/components/atoms/ExportButton.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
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
const copiedKey = ref('')
let copiedTimer: ReturnType<typeof setTimeout> | undefined
onScopeDispose(() => clearTimeout(copiedTimer))
async function copyText(text: string, key: string) {
  if (!text) return
  try {
    await navigator.clipboard.writeText(text)
    copiedKey.value = key
    clearTimeout(copiedTimer)
    copiedTimer = setTimeout(() => {
      if (copiedKey.value === key) copiedKey.value = ''
    }, 1800)
  } catch {
    copiedKey.value = ''
  }
}
function statusVariant(status: LedgerRow['status']) {
  if (status === 'paid') return 'success'
  if (status === 'rejected' || status === 'cancelled') return 'destructive'
  if (status === 'approved' || status === 'registered') return 'info'
  return 'warning'
}
</script>
<template>
  <Card accent="yellow" class="list-row-virtual space-y-2 rounded-2xl wrap-anywhere">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex min-w-0 items-start gap-2.5">
        <Checkbox
          v-if="!exportsOnly"
          class="mt-1"
          :model-value="selected"
          :disabled="busy"
          :aria-label="'Rechnung ' + row.number + ' auswählen'"
          @update:model-value="emit('toggle', row.id)"
        />
        <div class="min-w-0 space-y-1">
          <div class="flex flex-wrap items-center gap-2">
            <h3 class="font-display font-semibold tracking-tight">{{ row.number }}</h3>
            <Button
              type="button"
              variant="ghost"
              size="icon"
              class="size-7 rounded-full"
              :aria-label="'Rechnungsnummer ' + row.number + ' kopieren'"
              @click="copyText(row.number, 'num-' + row.id)"
            >
              <Check v-if="copiedKey === 'num-' + row.id" class="size-3.5" aria-hidden="true" />
              <Copy v-else class="size-3.5" aria-hidden="true" />
            </Button>
            <Badge :variant="statusVariant(row.status)">{{ statusLabel }}</Badge>
          </div>
          <p class="text-sm text-muted-foreground">
            {{ row.organisation_name }} · {{ invoiceDate(row.issued_on) }} · Fällig
            {{ invoiceDate(row.due_on) }}
          </p>
        </div>
      </div>
      <Button
        v-if="exportsOnly"
        :variant="selected ? 'default' : 'tinted'"
        shape="pill"
        :aria-pressed="selected"
        :disabled="busy || (!selected && selectionFull)"
        @click="emit('toggle', row.id)"
        >{{ selected ? 'Ausgewählt' : 'Auswählen' }}</Button
      >
      <ExportButton v-else format="pdf" class="rounded-full" :disabled="busy" @click="emit('pdf', row)"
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
      variant="tinted"
      shape="pill"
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
      <div
        v-for="payment in row.payments"
        :key="payment.id"
        class="flex flex-wrap items-center gap-2 border-b border-hairline/80 py-1.5 last:border-b-0"
      >
        <span>{{ payment.reference }}</span>
        <Button
          v-if="payment.reference"
          type="button"
          variant="ghost"
          size="icon"
          class="size-6 rounded-full"
          :aria-label="'Zahlungsreferenz ' + payment.reference + ' kopieren'"
          @click="copyText(payment.reference, 'pay-' + payment.id)"
        >
          <Check v-if="copiedKey === 'pay-' + payment.id" class="size-3" aria-hidden="true" />
          <Copy v-else class="size-3" aria-hidden="true" />
        </Button>
        <Badge :variant="payment.voided_at ? 'destructive' : payment.reverses_id ? 'warning' : 'success'">{{
          payment.voided_at ? 'Storniert' : payment.reverses_id ? 'Rückzahlung' : 'Zahlung'
        }}</Badge>
        <span class="tabular-nums">{{ money(payment.amount, payment.currency) }}</span>
      </div>
    </Disclosure>
  </Card>
</template>
