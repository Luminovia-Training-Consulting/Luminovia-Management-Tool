<script setup lang="ts">
import { computed, onScopeDispose, ref } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { localMinute } from '~/lib/agenda-command'
import { invoiceDate, financeStatuses, money, type FinanceInvoice } from '~/lib/finance'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
const props = defineProps<{ record: FinanceInvoice; busy: boolean; staff: boolean }>()
const emit = defineEmits<{
  labels: [value: string]
  download: []
  review: [status: string, note: string]
  pay: [amount: string, at: string, reference: string]
}>()
const labels = ref(props.record.labels?.join(', ') ?? '')
const choice = ref('')
const note = ref(props.record.note ?? '')
const open = computed(
  () => (Math.round(props.record.total_amount * 100) - Math.round(props.record.paid_amount * 100)) / 100,
)
const amount = ref(open.value.toFixed(2))
const reference = ref('')
const paidAt = ref(localMinute(new Date()))
const zone = Intl.DateTimeFormat().resolvedOptions().timeZone
const copied = ref(false)
let copiedTimer: ReturnType<typeof setTimeout> | undefined
onScopeDispose(() => clearTimeout(copiedTimer))
const decisionItems = [
  selectItem('Bitte auswählen', ''),
  selectItem('Freigeben', 'approved'),
  selectItem('Ablehnen', 'rejected'),
  selectItem('Stornieren', 'cancelled'),
]
async function copyNumber() {
  if (!props.record.number) return
  try {
    await navigator.clipboard.writeText(props.record.number)
    copied.value = true
    clearTimeout(copiedTimer)
    copiedTimer = setTimeout(() => {
      copied.value = false
    }, 1800)
  } catch {
    copied.value = false
  }
}
function statusColor(status: FinanceInvoice['status']): 'success' | 'error' | 'info' | 'warning' {
  if (status === 'paid') return 'success'
  if (status === 'rejected' || status === 'cancelled') return 'error'
  if (status === 'approved') return 'info'
  return 'warning'
}
</script>
<template>
  <div class="space-y-5 text-sm wrap-anywhere">
    <UCard :class="[portalCardClass({ accent: 'yellow' }), 'rounded-xl']" :ui="{ body: 'space-y-2 p-4' }">
      <div class="flex flex-wrap items-center gap-2">
        <h3 class="font-display font-semibold tracking-tight">
          {{ record.number }} · {{ record.user_name }}
        </h3>
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          size="xs"
          square
          :icon="copied ? 'i-lucide-check' : 'i-lucide-copy'"
          class="size-7 min-h-0 rounded-full p-0"
          :aria-label="'Rechnungsnummer ' + record.number + ' kopieren'"
          @click="copyNumber"
        />
        <UBadge :color="statusColor(record.status)" variant="subtle">{{
          financeStatuses[record.status]
        }}</UBadge>
      </div>
      <p class="text-muted-foreground">
        Rechnungsdatum {{ invoiceDate(record.issued_on) }} · Fällig {{ invoiceDate(record.due_on) }}
      </p>
      <p class="font-display text-base font-semibold tabular-nums">
        {{ money(record.total_amount, record.currency) }}
      </p>
      <p class="tabular-nums">Offen {{ money(open, record.currency) }}</p>
      <p v-if="record.note" class="whitespace-pre-line">{{ record.note }}</p>
      <UButton color="primary" variant="soft" class="rounded-full" :disabled="busy" @click="emit('download')"
        >Rechnungs-PDF herunterladen</UButton
      >
    </UCard>
    <PortalDisclosure trigger-class="font-medium" content-class="space-y-2" label="Schlagwörter bearbeiten">
      <form class="grid gap-2" @submit.prevent="emit('labels', labels)">
        <label class="grid gap-1 font-medium"
          >Bis zu 10 Schlagwörter mit Kommas trennen<UInput
            v-model="labels"
            :disabled="busy"
            maxlength="520" /></label
        ><UButton :disabled="busy" color="primary" variant="soft" class="rounded-full" type="submit"
          >Schlagwörter speichern</UButton
        >
      </form>
    </PortalDisclosure>
    <form
      v-if="staff && record.status !== 'paid' && !record.paid_amount"
      class="space-y-3 border-t border-hairline/80 pt-4"
      @submit.prevent="emit('review', choice, note)"
    >
      <label class="grid gap-1 font-medium"
        >Entscheidung<USelect
          :model-value="toSelectValue(choice)"
          :items="decisionItems"
          value-key="value"
          label-key="label"
          required
          :disabled="busy"
          @update:model-value="choice = fromSelectValue($event)"
      /></label>
      <label class="grid gap-1 font-medium"
        >Prüfnotiz<UTextarea v-model="note" :disabled="busy" maxlength="2000" :rows="3"
      /></label>
      <UButton
        type="submit"
        class="rounded-full"
        :disabled="busy || !choice"
        :color="choice === 'approved' ? 'primary' : 'error'"
        >{{
          choice === 'approved'
            ? 'Rechnung freigeben'
            : choice === 'rejected'
              ? 'Rechnung ablehnen'
              : choice === 'cancelled'
                ? 'Rechnung stornieren'
                : 'Entscheidung bestätigen'
        }}</UButton
      >
    </form>
    <form
      v-if="staff && record.status === 'approved' && open > 0"
      class="space-y-3 border-t border-hairline/80 pt-4"
      @submit.prevent="emit('pay', amount, paidAt, reference)"
    >
      <h3 class="font-display font-semibold tracking-tight">Zahlung erfassen</h3>
      <label class="grid gap-1 font-medium"
        >Betrag in {{ record.currency
        }}<UInput v-model="amount" inputmode="decimal" :disabled="busy" required
      /></label>
      <label class="grid gap-1 font-medium"
        >Zahlungszeitpunkt · {{ zone
        }}<UInput type="datetime-local" v-model="paidAt" :disabled="busy" required
      /></label>
      <label class="grid gap-1 font-medium"
        >Referenz<UInput v-model="reference" maxlength="200" :disabled="busy"
      /></label>
      <UButton type="submit" class="rounded-full" :disabled="busy">Zahlung buchen</UButton>
    </form>
  </div>
</template>
