<script setup lang="ts">
import ExportButton from '~/components/atoms/ExportButton.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { invoiceDate, money } from '~/lib/finance'
import type { CustomerCreditNote, CustomerSettlement, SettlementInvoice } from '~/lib/finance-ledger-schema'
import { portalCardClass } from '~/lib/tones'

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
function statusColor(status: CustomerSettlement['status']) {
  if (status === 'settled' || status === 'refunded') return 'success'
  if (status === 'fully_credited') return 'info'
  if (status === 'partially_paid' || status === 'refund_due') return 'warning'
  return 'neutral'
}
</script>

<template>
  <UCard :class="[portalCardClass({ accent: 'yellow' }), 'rounded-xl']" :ui="{ body: 'space-y-3 p-4' }">
    <div class="flex flex-wrap items-center gap-2">
      <h3 class="font-display font-semibold tracking-tight">
        {{ invoice?.organisation_name ?? invoice?.number }}
      </h3>
      <UBadge :color="statusColor(data.status)" variant="soft">{{ statuses[data.status] }}</UBadge>
    </div>
    <dl class="divide-y divide-hairline/60">
      <div v-for="(label, key) in totals" :key="key" class="flex flex-wrap justify-between gap-2 py-1.5">
        <dt class="text-muted-foreground">{{ label }}</dt>
        <dd class="font-medium tabular-nums">{{ money(data[key], data.currency) }}</dd>
      </div>
    </dl>
  </UCard>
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
      <InfiniteSentinel v-if="more && !busy" @visible="emit('loadMore')" />
      <div class="flex flex-wrap gap-2">
        <UButton
          color="primary"
          variant="soft"
          class="rounded-full ring-1 ring-inset ring-primary/25"
          :disabled="busy"
          @click="emit('openRegister')"
          >Gutschrift erfassen</UButton
        >
      </div>
    </div>
    <PortalDisclosure label="Buchungsverlauf">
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
    </PortalDisclosure>
  </template>
</template>
