<script setup lang="ts">
import Badge from '~/components/ui/Badge.vue'
import { financeStatuses, money, invoiceDate, type FinanceInvoice } from '~/lib/finance'

defineProps<{ invoice: FinanceInvoice; staff: boolean }>()
</script>
<template>
  <li class="flex flex-wrap items-start justify-between gap-3 p-4 text-sm">
    <div class="min-w-0 space-y-1.5">
      <div class="flex flex-wrap items-center gap-2">
        <strong class="wrap-anywhere">{{ invoice.number }}</strong>
        <Badge :variant="invoice.status === 'paid' ? 'success' : 'secondary'">{{
          financeStatuses[invoice.status]
        }}</Badge>
      </div>
      <p v-if="staff" class="wrap-anywhere">{{ invoice.user_name }}</p>
      <p class="text-xs text-muted-foreground">
        Ausgestellt am {{ invoiceDate(invoice.issued_on) }} · Fällig am {{ invoiceDate(invoice.due_on) }}
      </p>
    </div>
    <div class="space-y-1 tabular-nums sm:text-right">
      <p class="font-semibold">{{ money(invoice.total_amount, invoice.currency) }}</p>
      <p class="text-xs text-muted-foreground">Bezahlt {{ money(invoice.paid_amount, invoice.currency) }}</p>
    </div>
  </li>
</template>
