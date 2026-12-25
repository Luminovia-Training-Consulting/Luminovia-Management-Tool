<script setup lang="ts">
import { onScopeDispose, ref } from 'vue'
import ExportButton from '~/components/atoms/ExportButton.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { invoiceDate, money } from '~/lib/finance'
import type { LedgerRow } from '~/lib/finance-ledger-schema'
import { portalCardClass } from '~/lib/tones'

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
function statusColor(status: LedgerRow['status']) {
  if (status === 'paid') return 'success'
  if (status === 'rejected' || status === 'cancelled') return 'error'
  if (status === 'approved' || status === 'registered') return 'info'
  return 'warning'
}
</script>
<template>
  <UCard
    :class="[portalCardClass({ accent: 'yellow' }), 'list-row-virtual rounded-2xl wrap-anywhere']"
    :ui="{ body: 'space-y-2 p-5' }"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex min-w-0 items-start gap-2.5">
        <UCheckbox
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
            <UButton
              type="button"
              color="neutral"
              variant="ghost"
              size="sm"
              square
              class="size-11 min-h-11 rounded-full p-0 lg:size-7 lg:min-h-0"
              :aria-label="'Rechnungsnummer ' + row.number + ' kopieren'"
              @click="copyText(row.number, 'num-' + row.id)"
            >
              <UIcon
                :name="copiedKey === 'num-' + row.id ? 'i-lucide-check' : 'i-lucide-copy'"
                class="size-3.5"
                aria-hidden="true"
              />
            </UButton>
            <UBadge :color="statusColor(row.status)" variant="soft">{{ statusLabel }}</UBadge>
          </div>
          <p class="text-sm text-muted">
            {{ row.organisation_name }} · {{ invoiceDate(row.issued_on) }} · Fällig
            {{ invoiceDate(row.due_on) }}
          </p>
        </div>
      </div>
      <UButton
        v-if="exportsOnly"
        color="primary"
        :variant="selected ? 'solid' : 'soft'"
        class="rounded-full"
        :aria-pressed="selected"
        :disabled="busy || (!selected && selectionFull)"
        @click="emit('toggle', row.id)"
        >{{ selected ? 'Ausgewählt' : 'Auswählen' }}</UButton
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
    <UButton
      v-if="row.kind === 'customer_invoice' && !exportsOnly"
      color="primary"
      variant="soft"
      size="sm"
      class="rounded-full"
      :disabled="busy"
      @click="emit('inspect', row)"
      >Abrechnung ansehen</UButton
    >
    <PortalDisclosure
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
        <UButton
          v-if="payment.reference"
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          square
          class="size-11 min-h-11 rounded-full p-0 lg:size-6 lg:min-h-0"
          :aria-label="'Zahlungsreferenz ' + payment.reference + ' kopieren'"
          @click="copyText(payment.reference, 'pay-' + payment.id)"
        >
          <UIcon
            :name="copiedKey === 'pay-' + payment.id ? 'i-lucide-check' : 'i-lucide-copy'"
            class="size-3"
            aria-hidden="true"
          />
        </UButton>
        <UBadge
          :color="payment.voided_at ? 'error' : payment.reverses_id ? 'warning' : 'success'"
          variant="soft"
          >{{ payment.voided_at ? 'Storniert' : payment.reverses_id ? 'Rückzahlung' : 'Zahlung' }}</UBadge
        >
        <span class="tabular-nums">{{ money(payment.amount, payment.currency) }}</span>
      </div>
    </PortalDisclosure>
  </UCard>
</template>
