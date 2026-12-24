<script setup lang="ts">
import { onScopeDispose, ref, watch } from 'vue'
import { Check, Copy } from 'lucide-vue-next'
import Alert from '~/components/ui/Alert.vue'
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
function selectPayment(id = '') {
  reversingId.value = id
  reason.value = ''
}
function statusVariant(status: FinanceInvoice['status']) {
  if (status === 'paid') return 'success'
  if (status === 'rejected' || status === 'cancelled') return 'destructive'
  if (status === 'approved') return 'info'
  return 'warning'
}
watch(
  () => props.open,
  () => selectPayment(),
)
</script>
<template>
  <li class="list-row-virtual flex flex-wrap items-start justify-between gap-3 p-4 text-sm">
    <div class="min-w-0 space-y-1.5">
      <div class="flex flex-wrap items-center gap-2">
        <strong class="wrap-anywhere">{{ invoice.number }}</strong>
        <Button
          type="button"
          variant="ghost"
          size="icon"
          class="size-7 rounded-full"
          :aria-label="'Rechnungsnummer ' + invoice.number + ' kopieren'"
          @click="copyText(invoice.number, 'number')"
        >
          <Check v-if="copiedKey === 'number'" class="size-3.5" aria-hidden="true" />
          <Copy v-else class="size-3.5" aria-hidden="true" />
        </Button>
        <Badge :variant="statusVariant(invoice.status)">{{ financeStatuses[invoice.status] }}</Badge>
      </div>
      <p v-if="staff" class="wrap-anywhere">{{ invoice.user_name }}</p>
      <p v-if="invoice.note" class="whitespace-pre-line wrap-anywhere">{{ invoice.note }}</p>
      <p v-if="invoice.labels?.length" class="text-xs text-muted-foreground wrap-anywhere">
        {{ invoice.labels.join(' · ') }}
      </p>
      <p class="text-xs text-muted-foreground">
        Ausgestellt am {{ invoiceDate(invoice.issued_on) }} · Fällig am {{ invoiceDate(invoice.due_on) }}
      </p>
    </div>
    <div class="space-y-1 tabular-nums sm:text-right">
      <p class="font-semibold">{{ money(invoice.total_amount, invoice.currency) }}</p>
      <p class="text-xs text-muted-foreground">Bezahlt {{ money(invoice.paid_amount, invoice.currency) }}</p>
    </div>
    <div class="w-full space-y-2">
      <div class="flex flex-wrap items-center gap-2">
        <Button size="sm" variant="tinted" shape="pill" @click="$emit('inspect')">{{
          staff ? 'Rechnung prüfen' : 'Rechnungsdetails'
        }}</Button>
        <Button variant="link" size="sm" shape="pill" :aria-expanded="open" @click="$emit('payments')"
          >Zahlungsverlauf</Button
        >
      </div>
      <template v-if="open">
        <Alert v-if="loading" tone="info">Zahlungen werden geladen …</Alert>
        <Alert v-else-if="failure" tone="destructive">
          Zahlungen nicht verfügbar.
          <Button variant="link" shape="pill" size="sm" @click="$emit('retry')">Erneut versuchen</Button>
        </Alert>
        <Alert v-else-if="!payments.length" tone="default">Keine Zahlungen erfasst.</Alert>
        <ol
          v-else
          class="space-y-2 divide-y divide-hairline/80 rounded-xl border border-hairline/80 bg-surface-muted/40 p-3"
        >
          <li v-for="item in payments" :key="item.id" class="pt-2 tabular-nums wrap-anywhere first:pt-0">
            <span class="inline-flex flex-wrap items-center gap-1.5">
              <span>
                {{ financeTime(item.paid_at) }} ·
                <span :class="{ 'line-through': item.voided_at }">{{
                  money(item.amount, item.currency)
                }}</span>
                {{ item.reference }}
              </span>
              <Button
                v-if="item.reference"
                type="button"
                variant="ghost"
                size="icon"
                class="size-6 rounded-full"
                :aria-label="'Zahlungsreferenz ' + item.reference + ' kopieren'"
                @click="copyText(item.reference, 'pay-' + item.id)"
              >
                <Check v-if="copiedKey === 'pay-' + item.id" class="size-3" aria-hidden="true" />
                <Copy v-else class="size-3" aria-hidden="true" />
              </Button>
            </span>
            <span v-if="item.voided_at" class="text-muted-foreground">Storniert {{ item.void_reason }}</span>
            <template v-if="staff && !item.voided_at">
              <Button
                v-if="reversingId !== item.id"
                variant="link"
                size="sm"
                shape="pill"
                :disabled="reversing"
                @click="selectPayment(item.id)"
                >Zahlung stornieren</Button
              >
              <form v-else class="mt-2 space-y-2" @submit.prevent="$emit('reverse', item, reason)">
                <label class="grid gap-1 font-medium"
                  >Stornogrund<Textarea v-model="reason" :disabled="reversing" required maxlength="2000"
                /></label>
                <div class="flex flex-wrap gap-2">
                  <Button
                    type="submit"
                    shape="pill"
                    variant="destructive"
                    :disabled="!reason.trim() || reversing"
                    >Stornierung bestätigen</Button
                  >
                  <Button variant="ghost" shape="pill" :disabled="reversing" @click="selectPayment()"
                    >Abbrechen</Button
                  >
                </div>
                <Alert v-if="reverseError" tone="destructive">
                  Stornierung nicht bestätigt. Aktualisiere die Zahlungen.
                </Alert>
              </form>
            </template>
          </li>
        </ol>
      </template>
    </div>
  </li>
</template>
