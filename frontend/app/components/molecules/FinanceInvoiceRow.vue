<script setup lang="ts">
import { ref, watch } from 'vue'
import Textarea from '~/components/ui/Textarea.vue'
import Button from '~/components/ui/Button.vue'
import { financeTime, type Payment } from '~/lib/finance-details'
import Badge from '~/components/ui/Badge.vue'
import { financeStatuses, money, invoiceDate, type FinanceInvoice } from '~/lib/finance'

const props = defineProps<{
  reversing?: boolean
  reverseError?: boolean
  invoice: FinanceInvoice
  staff: boolean
  open: boolean
  payments: Payment[]
  failure?: string
  loading: boolean
}>()
defineEmits<{ payments: []; retry: []; inspect: []; reverse: [payment: Payment, reason: string] }>()
const reversingId = ref('')
const reason = ref('')
function selectPayment(id = '') {
  reversingId.value = id
  reason.value = ''
}
watch(
  () => props.open,
  () => selectPayment(),
)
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
      <p v-if="invoice.note" class="whitespace-pre-line wrap-anywhere">{{ invoice.note }}</p>
      <p v-if="invoice.labels?.length" class="text-xs wrap-anywhere">{{ invoice.labels.join(' · ') }}</p>
      <p class="text-xs text-muted-foreground">
        Ausgestellt am {{ invoiceDate(invoice.issued_on) }} · Fällig am {{ invoiceDate(invoice.due_on) }}
      </p>
    </div>
    <div class="space-y-1 tabular-nums sm:text-right">
      <p class="font-semibold">{{ money(invoice.total_amount, invoice.currency) }}</p>
      <p class="text-xs text-muted-foreground">Bezahlt {{ money(invoice.paid_amount, invoice.currency) }}</p>
    </div>
    <div class="w-full space-y-2">
      <Button size="sm" variant="outline" @click="$emit('inspect')">{{
        staff ? 'Rechnung prüfen' : 'Rechnungsdetails'
      }}</Button>
      <Button variant="link" size="sm" :aria-expanded="open" @click="$emit('payments')"
        >Zahlungsverlauf</Button
      >
      <template v-if="open">
        <p v-if="loading" role="status">Zahlungen werden geladen …</p>
        <p v-else-if="failure" role="alert">
          Zahlungen nicht verfügbar. <Button variant="link" @click="$emit('retry')">Erneut versuchen</Button>
        </p>
        <p v-else-if="!payments.length">Keine Zahlungen erfasst.</p>
        <ol v-else class="space-y-2">
          <li v-for="item in payments" :key="item.id" class="wrap-anywhere">
            {{ financeTime(item.paid_at) }} ·
            <span :class="{ 'line-through': item.voided_at }">{{ money(item.amount, item.currency) }}</span>
            {{ item.reference }} <span v-if="item.voided_at">Storniert {{ item.void_reason }}</span>
            <template v-if="staff && !item.voided_at">
              <Button
                v-if="reversingId !== item.id"
                variant="link"
                size="sm"
                :disabled="reversing"
                @click="selectPayment(item.id)"
                >Zahlung stornieren</Button
              >
              <form v-else class="mt-2 space-y-2" @submit.prevent="$emit('reverse', item, reason)">
                <label class="grid gap-1"
                  >Stornogrund<Textarea v-model="reason" :disabled="reversing" required maxlength="2000"
                /></label>
                <Button type="submit" variant="destructive" :disabled="!reason.trim() || reversing"
                  >Stornierung bestätigen</Button
                >
                <Button variant="ghost" :disabled="reversing" @click="selectPayment()">Abbrechen</Button>
                <p v-if="reverseError" role="alert">
                  Stornierung nicht bestätigt. Aktualisiere die Zahlungen.
                </p>
              </form>
            </template>
          </li>
        </ol>
      </template>
    </div>
  </li>
</template>
