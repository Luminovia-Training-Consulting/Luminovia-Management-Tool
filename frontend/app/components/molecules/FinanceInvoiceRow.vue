<script setup lang="ts">
import { onScopeDispose, ref, watch } from 'vue'
import { financeTime, type Payment } from '~/lib/finance-details'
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
function statusColor(status: FinanceInvoice['status']) {
  if (status === 'paid') return 'success'
  if (status === 'rejected' || status === 'cancelled') return 'error'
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
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          square
          class="size-11 min-h-11 rounded-full p-0 lg:size-7 lg:min-h-0"
          :aria-label="'Rechnungsnummer ' + invoice.number + ' kopieren'"
          @click="copyText(invoice.number, 'number')"
        >
          <UIcon
            :name="copiedKey === 'number' ? 'i-lucide-check' : 'i-lucide-copy'"
            class="size-3.5"
            aria-hidden="true"
          />
        </UButton>
        <UBadge :color="statusColor(invoice.status)" variant="soft">{{
          financeStatuses[invoice.status]
        }}</UBadge>
      </div>
      <p v-if="staff" class="wrap-anywhere">{{ invoice.user_name }}</p>
      <p v-if="invoice.note" class="whitespace-pre-line wrap-anywhere">{{ invoice.note }}</p>
      <p v-if="invoice.labels?.length" class="text-xs text-muted wrap-anywhere">
        {{ invoice.labels.join(' · ') }}
      </p>
      <p class="text-xs text-muted">
        Ausgestellt am {{ invoiceDate(invoice.issued_on) }} · Fällig am {{ invoiceDate(invoice.due_on) }}
      </p>
    </div>
    <div class="space-y-1 tabular-nums sm:text-right">
      <p class="font-semibold">{{ money(invoice.total_amount, invoice.currency) }}</p>
      <p class="text-xs text-muted">Bezahlt {{ money(invoice.paid_amount, invoice.currency) }}</p>
    </div>
    <div class="w-full space-y-2">
      <div class="flex flex-wrap items-center gap-2">
        <UButton color="primary" variant="soft" size="sm" class="rounded-full" @click="$emit('inspect')">{{
          staff ? 'Rechnung prüfen' : 'Rechnungsdetails'
        }}</UButton>
        <UButton
          color="primary"
          variant="link"
          size="sm"
          class="rounded-full"
          :aria-expanded="open"
          @click="$emit('payments')"
          >Zahlungsverlauf</UButton
        >
      </div>
      <template v-if="open">
        <UAlert v-if="loading" color="info" variant="soft" role="status" title="Zahlungen werden geladen …" />
        <UAlert
          v-else-if="failure"
          color="error"
          variant="soft"
          role="alert"
          orientation="horizontal"
          title="Zahlungen nicht verfügbar."
        >
          <template #actions>
            <UButton color="primary" variant="link" size="sm" class="rounded-full" @click="$emit('retry')"
              >Erneut versuchen</UButton
            >
          </template>
        </UAlert>
        <UAlert
          v-else-if="!payments.length"
          color="neutral"
          variant="soft"
          role="status"
          title="Keine Zahlungen erfasst."
        />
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
              <UButton
                v-if="item.reference"
                type="button"
                color="neutral"
                variant="ghost"
                size="sm"
                square
                class="size-11 min-h-11 rounded-full p-0 lg:size-6 lg:min-h-0"
                :aria-label="'Zahlungsreferenz ' + item.reference + ' kopieren'"
                @click="copyText(item.reference, 'pay-' + item.id)"
              >
                <UIcon
                  :name="copiedKey === 'pay-' + item.id ? 'i-lucide-check' : 'i-lucide-copy'"
                  class="size-3"
                  aria-hidden="true"
                />
              </UButton>
            </span>
            <span v-if="item.voided_at" class="text-muted">Storniert {{ item.void_reason }}</span>
            <template v-if="staff && !item.voided_at">
              <UButton
                v-if="reversingId !== item.id"
                color="primary"
                variant="link"
                size="sm"
                class="rounded-full"
                :disabled="reversing"
                @click="selectPayment(item.id)"
                >Zahlung stornieren</UButton
              >
              <UForm
                v-else
                :state="{ reason }"
                :loading-auto="false"
                class="mt-2 space-y-2"
                @submit="$emit('reverse', item, reason)"
              >
                <UFormField label="Stornogrund" required>
                  <UTextarea
                    v-model="reason"
                    :disabled="reversing"
                    required
                    maxlength="2000"
                    class="w-full"
                  />
                </UFormField>
                <div class="flex flex-wrap gap-2">
                  <UButton
                    type="submit"
                    color="error"
                    variant="solid"
                    class="rounded-full"
                    :disabled="!reason.trim() || reversing"
                    >Stornierung bestätigen</UButton
                  >
                  <UButton
                    type="button"
                    color="neutral"
                    variant="ghost"
                    class="rounded-full"
                    :disabled="reversing"
                    @click="selectPayment()"
                    >Abbrechen</UButton
                  >
                </div>
                <UAlert
                  v-if="reverseError"
                  color="error"
                  variant="soft"
                  role="alert"
                  title="Stornierung nicht bestätigt. Aktualisiere die Zahlungen."
                />
              </UForm>
            </template>
          </li>
        </ol>
      </template>
    </div>
  </li>
</template>
