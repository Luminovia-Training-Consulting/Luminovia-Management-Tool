<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { localMinute } from '~/lib/agenda-command'
import { computed, ref } from 'vue'
import Button from '~/components/ui/Button.vue'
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
</script>
<template>
  <div class="space-y-5 text-sm wrap-anywhere">
    <div class="space-y-2">
      <h3 class="font-semibold">{{ record.number }} · {{ record.user_name }}</h3>
      <Badge>{{ financeStatuses[record.status] }}</Badge>
      <p>Rechnungsdatum {{ invoiceDate(record.issued_on) }} · Fällig {{ invoiceDate(record.due_on) }}</p>
      <p class="text-base font-semibold tabular-nums">{{ money(record.total_amount, record.currency) }}</p>
      <p>Offen {{ money(open, record.currency) }}</p>
      <p v-if="record.note" class="whitespace-pre-line">{{ record.note }}</p>
      <Button variant="outline" :disabled="busy" @click="emit('download')"
        >Rechnungs-PDF herunterladen</Button
      >
    </div>
    <Disclosure trigger-class="font-medium" content-class="space-y-2" label="Schlagwörter bearbeiten">
      <form class="grid gap-2" @submit.prevent="emit('labels', labels)">
        <label
          >Bis zu 10 Schlagwörter mit Kommas trennen<Input
            v-model="labels"
            :disabled="busy"
            maxlength="520" /></label
        ><Button :disabled="busy" variant="outline" type="submit">Schlagwörter speichern</Button>
      </form>
    </Disclosure>
    <form
      v-if="staff && record.status !== 'paid' && !record.paid_amount"
      class="space-y-3 border-t pt-4"
      @submit.prevent="emit('review', choice, note)"
    >
      <label class="grid gap-1"
        >Entscheidung<Select required v-model="choice" :disabled="busy">
          <option value="">Bitte auswählen</option>
          <option value="approved">Freigeben</option>
          <option value="rejected">Ablehnen</option>
          <option value="cancelled">Stornieren</option>
        </Select></label
      >
      <label class="grid gap-1"
        >Prüfnotiz<Textarea v-model="note" :disabled="busy" maxlength="2000" rows="3"
      /></label>
      <Button
        type="submit"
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
      class="space-y-3 border-t pt-4"
      @submit.prevent="emit('pay', amount, paidAt, reference)"
    >
      <h3 class="font-semibold">Zahlung erfassen</h3>
      <label class="grid gap-1"
        >Betrag in {{ record.currency }}<Input v-model="amount" inputmode="decimal" :disabled="busy" required
      /></label>
      <label class="grid gap-1"
        >Zahlungszeitpunkt · {{ zone
        }}<Input type="datetime-local" v-model="paidAt" :disabled="busy" required
      /></label>
      <label class="grid gap-1">Referenz<Input v-model="reference" maxlength="200" :disabled="busy" /></label>
      <Button type="submit" :disabled="busy">Zahlung buchen</Button>
    </form>
  </div>
</template>
