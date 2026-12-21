<script setup lang="ts">
import { computed, ref, reactive, shallowRef, onMounted, onScopeDispose, watch } from 'vue'
import { useRuntimeConfig } from '#app'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { downloadIntakePdf as downloadPinnedInvoicePdf, downloadVersion } from '~/lib/document-download'
import { financeError, invoiceDate, money, type FinanceError } from '~/lib/finance'
import { requestKey, type Attempt } from '~/lib/finance-actions'
import {
  creditNotes,
  journalCommand,
  journalChoices,
  settlement,
  writeCustomer,
  type JournalInput,
} from '~/lib/finance-settlement'
import type { CustomerSettlement, CustomerCreditNote, SettlementInvoice } from '~/lib/finance-ledger-schema'
import type { FinanceRequest } from '~/lib/finance-routes'
import PanelDrawer from '~/components/molecules/PanelDrawer.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FinanceRegister from '~/components/templates/FinanceRegister.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Button from '~/components/ui/Button.vue'
const props = defineProps<{
  request: FinanceRequest
  invoice?: SettlementInvoice
  initial?: CustomerSettlement
  company: boolean
  manager: boolean
}>()
const emit = defineEmits<{ close: []; saved: []; denied: [] }>()
const client = usePortal(),
  { session } = usePortalAuth(),
  config = useRuntimeConfig().public
const controller = new AbortController()
onScopeDispose(() => controller.abort())
const busy = ref(false),
  failure = ref<FinanceError>(),
  errorText = ref(''),
  confirmed = ref(false)
const data = shallowRef<CustomerSettlement>(),
  notes = shallowRef<CustomerCreditNote[]>([]),
  more = ref(false)
const manager = computed(() => props.manager && !props.company && (!props.invoice || data.value?.can_manage))
const register = ref(!props.invoice)
const input = reactive<JournalInput>({ action: 'payment', target: '', reference: '', at: '', amount: '' })
const cash = computed(() => input.action === 'payment' || input.action === 'refund')
const choices = computed(() =>
  props.invoice && data.value ? journalChoices(props.invoice, data.value, notes.value)[input.action] : [],
)
const command = computed(() =>
  props.invoice && data.value && manager.value
    ? journalCommand(props.invoice, data.value, notes.value, input)
    : null,
)
const statuses = {
  open: 'Offen',
  partially_paid: 'Teilbezahlt',
  settled: 'Ausgeglichen',
  fully_credited: 'Vollständig gutgeschrieben',
  refund_due: 'Erstattung fällig',
  refunded: 'Erstattet',
}
const labels = {
  payment: 'Zahlung erfassen',
  reversePayment: 'Zahlung stornieren',
  apply: 'Gutschrift anrechnen',
  unapply: 'Anrechnung stornieren',
  refund: 'Erstattung erfassen',
  reverseRefund: 'Erstattung stornieren',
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
watch(
  () => input.action,
  () => {
    input.target = input.reference = input.amount = input.at = ''
    confirmed.value = false
  },
)
watch(
  command,
  () => {
    confirmed.value = false
  },
  { flush: 'sync' },
)
let initial = props.initial
let attempt: Attempt | undefined
async function load(append = false) {
  if (busy.value || !props.invoice) return
  busy.value = true
  failure.value = undefined
  errorText.value = ''
  try {
    if (!append) {
      notes.value = []
      data.value = initial ?? (await settlement(props.request, props.invoice, props.company))
      initial = undefined
    }
    if (manager.value) {
      const page = await creditNotes(props.request, props.invoice, notes.value.at(-1))
      const next = notes.value.concat(page.items)
      if (new Set(next.map((note) => note.id)).size !== next.length) throw new Error('duplicate_credit_note')
      notes.value = next
      more.value = page.has_more
    }
  } catch (error) {
    failure.value = financeError(error)
    data.value = undefined
    if (failure.value === 'denied') emit('denied')
  } finally {
    busy.value = false
  }
}
async function invoicePdf() {
  const pdf = data.value?.invoice_pdf
  if (!pdf || !manager.value || busy.value || !client || !session.value) return
  busy.value = true
  errorText.value = ''
  try {
    await downloadPinnedInvoicePdf({
      client,
      config,
      session: session.value,
      signal: controller.signal,
      documentId: pdf.document_id,
      versionId: pdf.document_version_id,
      name: 'Rechnung-' + props.invoice?.number + '.pdf',
    })
  } catch {
    errorText.value = 'PDF konnte nicht geladen werden.'
  } finally {
    busy.value = false
  }
}
async function pdf(note: CustomerCreditNote) {
  if (!client || !session.value || !manager.value || busy.value) return
  busy.value = true
  errorText.value = ''
  try {
    await downloadVersion({
      client,
      config,
      session: session.value,
      signal: controller.signal,
      documentId: note.document_id,
      versionId: note.document_version_id,
      sha256: note.document_sha256,
      name: 'Gutschrift-' + note.reference + '.pdf',
    })
  } catch {
    errorText.value = 'Gutschrift konnte nicht abgerufen werden.'
  } finally {
    busy.value = false
  }
}
async function submit() {
  if (!command.value || !confirmed.value || busy.value) return
  busy.value = true
  errorText.value = ''
  try {
    attempt = requestKey(command.value, attempt)
    await writeCustomer(props.request, command.value, attempt.key)
    emit('saved')
  } catch (error) {
    if (financeError(error) === 'denied') emit('denied')
    else
      errorText.value = 'Buchung nicht bestätigt. Bitte prüfen und mit identischen Angaben erneut versuchen.'
  } finally {
    busy.value = false
  }
}
function close() {
  if (!busy.value) emit('close')
}
function cancelRegister() {
  if (props.invoice) register.value = false
  else close()
}
onMounted(() => load())
</script>
<template>
  <PanelDrawer
    open
    :title="invoice ? 'Abrechnung · ' + invoice.number : 'Neue Kundenrechnung'"
    @update:open="close"
  >
    <FinanceRegister
      v-if="manager && register"
      :request="request"
      :invoice="invoice"
      @pending="busy = $event"
      @cancel="cancelRegister"
      @saved="emit('saved')"
      @denied="emit('denied')"
    />
    <AsyncState v-else-if="failure || !data" :state="failure ?? 'loading'" @retry="load()" />
    <div v-else class="space-y-4 break-words text-sm">
      <h3 class="font-semibold">
        {{ invoice?.organisation_name ?? invoice?.number }} · {{ statuses[data.status] }}
      </h3>
      <dl class="space-y-1">
        <div v-for="(label, key) in totals" :key="key" class="flex flex-wrap justify-between gap-2">
          <dt>{{ label }}</dt>
          <dd class="font-medium tabular-nums">{{ money(data[key], data.currency) }}</dd>
        </div>
      </dl>
      <template v-if="manager">
        <Button
          variant="outline"
          v-if="data.invoice_pdf && props.initial"
          :disabled="busy"
          @click="invoicePdf"
          >Rechnung als PDF</Button
        >
        <div class="space-y-2 border-t pt-3">
          <h3 class="font-semibold">Gutschriften</h3>
          <div v-for="note in notes" :key="note.id">
            <p>
              {{ note.reference }} · {{ invoiceDate(note.issued_on) }} ·
              {{ money(note.amount, note.currency) }}
            </p>
            <p>{{ note.reason }}</p>
            <Button variant="link" :disabled="busy" @click="pdf(note)">Gutschrift als PDF</Button>
          </div>
          <Button v-if="more" :disabled="busy" variant="outline" @click="load(true)"
            >Weitere Gutschriften</Button
          >
          <Button variant="outline" :disabled="busy" @click="register = true">Gutschrift erfassen</Button>
        </div>
        <details class="border-t pt-3">
          <summary class="cursor-pointer">Buchungsverlauf</summary>
          <ul class="space-y-2 py-2">
            <li v-for="item in data.payments ?? invoice?.payments" :key="item.id">
              Zahlung {{ item.reverses_id || item.voided_at ? '(Storno)' : '' }} · {{ item.reference }} ·
              {{ money(item.amount, data.currency) }}
            </li>
            <li v-for="item in data.credit_applications" :key="item.id">
              Anrechnung {{ item.reverses_id ? '(Storno)' : '' }} · {{ item.reference }} ·
              {{ money(item.amount, data.currency) }} · {{ item.reason }}
            </li>
            <li v-for="item in data.refunds" :key="item.id">
              Erstattung {{ item.reverses_id ? '(Storno)' : '' }} · {{ item.reference }} ·
              {{ money(item.amount, data.currency) }}
            </li>
          </ul>
        </details>
        <div class="space-y-3 border-t pt-3">
          <label class="grid gap-1"
            >Buchung<Select v-model="input.action" :disabled="busy"
              ><option v-for="(label, key) in labels" :key="key" :value="key">{{ label }}</option></Select
            ></label
          >
          <template v-if="cash">
            <label class="grid gap-1"
              >Betrag {{ data.currency
              }}<Input inputmode="decimal" v-model="input.amount" placeholder="0,00" :disabled="busy"
            /></label>
            <label class="grid gap-1"
              >Zeitpunkt (UTC)<Input type="datetime-local" v-model="input.at" :disabled="busy"
            /></label>
          </template>
          <label v-else class="grid gap-1"
            >Eintrag<Select v-model="input.target" :disabled="busy"
              ><option value="">{{ choices.length ? 'Bitte auswählen' : 'Keine passenden Einträge' }}</option>
              <option v-for="item in choices" :key="item.id" :value="item.id">
                {{ item.reference }} · {{ money(item.amount, data.currency) }}
              </option></Select
            ></label
          >
          <label class="grid gap-1"
            >{{ cash ? 'Referenz' : 'Begründung (mindestens 5 Zeichen)'
            }}<Input
              v-model="input.reference"
              :maxlength="input.action === 'refund' ? 120 : 1000"
              :disabled="busy"
          /></label>
          <Button
            :aria-pressed="confirmed"
            :variant="confirmed ? 'secondary' : 'outline'"
            :disabled="!command || busy"
            @click="confirmed = !confirmed"
            >{{ confirmed ? '✓ ' : '' }}Buchung geprüft</Button
          >
          <Button class="w-full" :disabled="!command || !confirmed || busy" @click="submit">{{
            labels[input.action]
          }}</Button>
          <p v-if="errorText" role="alert" class="text-destructive">{{ errorText }}</p>
        </div>
      </template>
    </div>
  </PanelDrawer>
</template>
