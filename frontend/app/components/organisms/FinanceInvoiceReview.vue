<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { localMinute } from '~/lib/agenda-command'
import { computed, onScopeDispose, ref } from 'vue'
import { Check, Copy } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Select from '~/components/ui/Select.vue'
import Input from '~/components/ui/Input.vue'
import Badge from '~/components/ui/Badge.vue'
import { invoiceDate, financeStatuses, money, type FinanceInvoice } from '~/lib/finance'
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
function statusVariant(status: FinanceInvoice['status']) {
  if (status === 'paid') return 'success'
  if (status === 'rejected' || status === 'cancelled') return 'destructive'
  if (status === 'approved') return 'info'
  return 'warning'
}
</script>
<template>
  <div class="space-y-5 text-sm wrap-anywhere">
    <Card accent="yellow" class="space-y-2 rounded-xl p-4">
      <div class="flex flex-wrap items-center gap-2">
        <h3 class="font-display font-semibold tracking-tight">
          {{ record.number }} · {{ record.user_name }}
        </h3>
        <Button
          type="button"
          variant="ghost"
          size="icon"
          class="size-7 rounded-full"
          :aria-label="'Rechnungsnummer ' + record.number + ' kopieren'"
          @click="copyNumber"
        >
          <Check v-if="copied" class="size-3.5" aria-hidden="true" />
          <Copy v-else class="size-3.5" aria-hidden="true" />
        </Button>
        <Badge :variant="statusVariant(record.status)">{{ financeStatuses[record.status] }}</Badge>
      </div>
      <p class="text-muted-foreground">
        Rechnungsdatum {{ invoiceDate(record.issued_on) }} · Fällig {{ invoiceDate(record.due_on) }}
      </p>
      <p class="font-display text-base font-semibold tabular-nums">
        {{ money(record.total_amount, record.currency) }}
      </p>
      <p class="tabular-nums">Offen {{ money(open, record.currency) }}</p>
      <p v-if="record.note" class="whitespace-pre-line">{{ record.note }}</p>
      <Button variant="tinted" shape="pill" :disabled="busy" @click="emit('download')"
        >Rechnungs-PDF herunterladen</Button
      >
    </Card>
    <Disclosure trigger-class="font-medium" content-class="space-y-2" label="Schlagwörter bearbeiten">
      <form class="grid gap-2" @submit.prevent="emit('labels', labels)">
        <label class="grid gap-1 font-medium"
          >Bis zu 10 Schlagwörter mit Kommas trennen<Input
            v-model="labels"
            :disabled="busy"
            maxlength="520" /></label
        ><Button :disabled="busy" variant="tinted" shape="pill" type="submit">Schlagwörter speichern</Button>
      </form>
    </Disclosure>
    <form
      v-if="staff && record.status !== 'paid' && !record.paid_amount"
      class="space-y-3 border-t border-hairline/80 pt-4"
      @submit.prevent="emit('review', choice, note)"
    >
      <label class="grid gap-1 font-medium"
        >Entscheidung<Select required v-model="choice" :disabled="busy">
          <option value="">Bitte auswählen</option>
          <option value="approved">Freigeben</option>
          <option value="rejected">Ablehnen</option>
          <option value="cancelled">Stornieren</option>
        </Select></label
      >
      <label class="grid gap-1 font-medium"
        >Prüfnotiz<Textarea v-model="note" :disabled="busy" maxlength="2000" rows="3"
      /></label>
      <Button
        type="submit"
        shape="pill"
        :disabled="busy || !choice"
        :variant="choice === 'approved' ? 'default' : 'destructive'"
        >{{
          choice === 'approved'
            ? 'Rechnung freigeben'
            : choice === 'rejected'
              ? 'Rechnung ablehnen'
              : choice === 'cancelled'
                ? 'Rechnung stornieren'
                : 'Entscheidung bestätigen'
        }}</Button
      >
    </form>
    <form
      v-if="staff && record.status === 'approved' && open > 0"
      class="space-y-3 border-t border-hairline/80 pt-4"
      @submit.prevent="emit('pay', amount, paidAt, reference)"
    >
      <h3 class="font-display font-semibold tracking-tight">Zahlung erfassen</h3>
      <label class="grid gap-1 font-medium"
        >Betrag in {{ record.currency }}<Input v-model="amount" inputmode="decimal" :disabled="busy" required
      /></label>
      <label class="grid gap-1 font-medium"
        >Zahlungszeitpunkt · {{ zone
        }}<Input type="datetime-local" v-model="paidAt" :disabled="busy" required
      /></label>
      <label class="grid gap-1 font-medium"
        >Referenz<Input v-model="reference" maxlength="200" :disabled="busy"
      /></label>
      <Button type="submit" shape="pill" :disabled="busy">Zahlung buchen</Button>
    </form>
  </div>
</template>
