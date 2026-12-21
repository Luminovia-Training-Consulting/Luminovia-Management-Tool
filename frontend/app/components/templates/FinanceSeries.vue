<script setup lang="ts">
import { computed, onMounted, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useRuntimeConfig } from '#app'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { financeError, invoiceDate, money, type FinanceMode, type FinanceError } from '~/lib/finance'
import { financeGuard, requestKey, type Attempt } from '~/lib/finance-actions'
import { sessionRequest } from '~/lib/order-request'
import { uploadDocument, uploadFailure } from '~/lib/document-upload'
import {
  readSeries,
  seriesCommand,
  sendSeries,
  type SeriesData,
  type SeriesForm,
  type SeriesAction,
} from '~/lib/finance-series'
import PanelDrawer from '~/components/molecules/PanelDrawer.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Select from '~/components/ui/Select.vue'
const props = defineProps<{ mode: FinanceMode; claim?: string; canSubmit: boolean }>()
const emit = defineEmits<{ close: []; saved: [message: string] }>()
const client = usePortal(),
  { session, permissions } = usePortalAuth(),
  config = useRuntimeConfig().public
const controller = new AbortController(),
  signal = controller.signal
onScopeDispose(() => controller.abort())
const state = shallowRef<SeriesData>(),
  form = ref<SeriesForm>(),
  confirmed = ref(false)
const busy = ref(false),
  failure = ref<FinanceError>(),
  errorText = ref('')
const file = shallowRef<File>()
let uploadId = '',
  attempt: Attempt | undefined
const labels = {
  approve: 'Freigabe erteilen',
  revoke: 'Freigabe widerrufen',
  propose: 'Korrektur vorschlagen',
  acknowledge: 'Korrektur anerkennen',
  dispute: 'Korrektur beanstanden',
  withdraw: 'Korrektur zurückziehen',
  repayment: 'Rückzahlung erfassen',
  void: 'Rückzahlung stornieren',
  submit: 'Rechnung einreichen',
  exception: 'Ausnahmerechnung einreichen',
}
const statuses = {
  ready: 'Freigegeben',
  stale: 'Erneute Prüfung nötig',
  submitted: 'Eingereicht',
  approved: 'Genehmigt',
  paid: 'Bezahlt',
  revoked: 'Widerrufen',
  proposed: 'Vorgeschlagen',
  acknowledged: 'Anerkannt',
  disputed: 'Beanstandet',
  settled: 'Ausgeglichen',
  withdrawn: 'Zurückgezogen',
}
const rules = computed(() =>
  form.value?.action === 'approve'
    ? state.value?.options
    : form.value?.action === 'propose'
      ? state.value?.adjustments.options
      : null,
)
const document = computed(() => form.value?.action === 'submit' || form.value?.action === 'exception')
const target = computed(() => {
  const id = form.value?.target
  return (
    state.value?.entries.find((row) => row.id === id) ??
    state.value?.exceptions.find((row) => row.id === id) ??
    state.value?.adjustments.entries.find(
      (row) => row.id === id || row.repayments.some((entry) => entry.id === id),
    )
  )
})
const command = computed(() => (state.value && form.value ? seriesCommand(state.value, form.value) : null))
watch(
  form,
  () => {
    confirmed.value = false
  },
  { deep: true, flush: 'sync' },
)
function context() {
  const auth = session.value
  if (!client || !auth || signal.aborted) throw new Error('session_changed')
  const ctx = { client, session: auth, permissions: permissions.value, signal }
  const request = (name: string, args: Record<string, unknown> = {}) =>
    sessionRequest(client, auth, name, args, signal)
  return { ctx, request }
}
async function load() {
  if (busy.value) return
  busy.value = true
  failure.value = undefined
  state.value = undefined
  try {
    const { ctx, request } = context()
    state.value = await readSeries(request, ctx.session.user.id, props.mode, props.claim)
  } catch (error) {
    if (!signal.aborted) failure.value = financeError(error)
  } finally {
    busy.value = false
  }
}
function select(action: SeriesAction, id = '') {
  file.value = undefined
  errorText.value = ''
  form.value = { action, target: id, contract: '', due: '', amount: '', note: '', number: '', document: '' }
  if (rules.value?.contracts.length === 1) form.value.contract = rules.value.contracts[0]!.id
}
function pick(pdf: File) {
  if (!form.value || busy.value) return
  form.value.document = ''
  file.value = pdf
  uploadId = crypto.randomUUID()
}
async function upload() {
  if (!form.value || busy.value || !file.value || !props.canSubmit || !document.value) return
  busy.value = true
  errorText.value = ''
  try {
    const { ctx } = context()
    await financeGuard(ctx, 'personal', true)
    const record = await uploadDocument(
      ctx.client,
      ctx.session,
      config,
      { scope: 'personal', kind: 'invoice' },
      file.value,
      uploadId,
      signal,
    )
    form.value.document = record.current_version_id
  } catch (error) {
    errorText.value = uploadFailure(error)
  } finally {
    busy.value = false
  }
}
async function submit() {
  if (!state.value || !form.value || !command.value || !confirmed.value || busy.value) return
  busy.value = true
  errorText.value = ''
  try {
    const { ctx, request } = context()
    await financeGuard(ctx, props.mode, document.value)
    attempt = requestKey(command.value, attempt)
    await sendSeries(request, state.value, form.value, attempt.key)
    if (!signal.aborted) receipt.value = 'Änderung der Abrechnung bestätigt.'
  } catch (error) {
    if (financeError(error) === 'denied') failure.value = 'denied'
    else errorText.value = 'Änderung nicht bestätigt. Bitte Abrechnung aktualisieren und Beleg prüfen.'
  } finally {
    busy.value = false
  }
}
const receipt = ref('')
function close() {
  if (receipt.value) {
    emit('saved', receipt.value)
    return
  }
  if (!busy.value) emit('close')
}
onMounted(load)
</script>
<template>
  <PanelDrawer open title="Teil- und Schlussrechnungen" @update:open="close">
    <div v-if="receipt" class="space-y-3">
      <p role="status">{{ receipt }}</p>
      <Button @click="close">Fertig</Button>
    </div>
    <AsyncState v-else-if="failure || !state" :state="failure ?? 'loading'" @retry="load" />
    <div v-else-if="form" class="space-y-3 break-words text-sm">
      <h3 class="font-semibold">{{ labels[form.action] }}</h3>
      <p>{{ target?.title ?? state.earning?.title }}</p>
      <p v-if="target && 'amount' in target">
        {{ money(target.amount, target.currency) }} · Fällig {{ invoiceDate(target.due_on) }}
      </p>
      <p v-if="target && 'balance' in target">
        Korrektur {{ money(target.balance, target.currency) }} · Offen
        {{ money(target.outstanding, target.currency) }}
      </p>
      <template v-if="rules">
        <p>
          Obergrenze {{ money(rules.ceiling, rules.currency) }} · Angerechnet
          {{ money(rules.credited, rules.currency) }}
        </p>
        <label class="grid gap-1"
          >Vertragsversion<Select v-model="form.contract" :disabled="busy"
            ><option value="">Bitte auswählen</option>
            <option v-for="contract in rules.contracts" :key="contract.id" :value="contract.id">
              {{ contract.kind === 'master' ? 'Hauptvertrag' : 'Nachtrag' }} · Version {{ contract.version }}
            </option></Select
          ></label
        >
      </template>
      <template v-if="document">
        <label class="grid gap-1"
          >Rechnungsnummer<Input v-model="form.number" maxlength="80" :disabled="busy"
        /></label>
        <FilePicker label="Rechnungsdatei" accept=".pdf" :disabled="busy" @select="pick" />
        <p v-if="file">{{ file.name }}</p>
        <Button v-if="!form.document" variant="outline" :disabled="busy || !file" @click="upload"
          >PDF hochladen</Button
        >
        <p v-else>PDF geprüft und gespeichert</p>
      </template>
      <label v-if="rules || form.action === 'repayment'" class="grid gap-1"
        >{{ form.action === 'propose' ? 'Geprüfter Gesamtbetrag' : 'Betrag'
        }}<Input inputmode="decimal" v-model="form.amount" :disabled="busy" placeholder="0,00"
      /></label>
      <label v-if="rules || document || form.action === 'repayment'" class="grid gap-1"
        >{{ document ? 'Ausstellungsdatum' : form.action === 'repayment' ? 'Zahlungseingang' : 'Fälligkeit'
        }}<Input type="date" v-model="form.due" :disabled="busy"
      /></label>
      <label v-if="!document && form.action !== 'acknowledge'" class="grid gap-1"
        >{{
          form.action === 'repayment'
            ? 'Referenz (mindestens 3 Zeichen)'
            : 'Begründung (mindestens 10 Zeichen)'
        }}<Textarea
          v-model="form.note"
          :maxlength="form.action === 'repayment' ? 200 : 1000"
          :disabled="busy"
      /></label>
      <Button
        :aria-pressed="confirmed"
        :variant="confirmed ? 'secondary' : 'outline'"
        :disabled="busy || !command"
        @click="confirmed = !confirmed"
        >{{ confirmed ? '✓ ' : '' }}Angaben geprüft</Button
      >
      <p role="alert" v-if="errorText" class="text-destructive">{{ errorText }}</p>
      <div class="flex flex-wrap gap-2">
        <Button :disabled="busy || !confirmed || !command" @click="submit">{{
          labels[form.action]
        }}</Button><Button :disabled="busy" variant="ghost" @click="form = undefined">Zurück</Button>
      </div>
    </div>
    <div v-else class="space-y-3 break-words text-sm">
      <Button variant="outline" @click="load">Aktualisieren</Button>
      <template v-if="state.options">
        <h3 class="font-semibold">{{ state.earning?.title }} · {{ state.earning?.lecturer_name }}</h3>
        <p>
          Obergrenze {{ money(state.options.ceiling, state.options.currency) }} · Angerechnet
          {{ money(state.options.credited, state.options.currency) }}
        </p>
        <Button
          v-if="state.options.contracts.length && (state.options.can_interim || state.options.can_final)"
          @click="select('approve')"
          >{{ state.options.can_interim ? 'Teilrechnung' : 'Schlussrechnung' }} freigeben</Button
        >
        <Button
          v-if="state.canCorrect && state.adjustments.options?.can_propose"
          variant="outline"
          @click="select('propose')"
          >{{ labels.propose }}</Button
        >
      </template>
      <AsyncState
        v-if="
          !state.options &&
          !state.entries.length &&
          !state.adjustments.entries.length &&
          !state.exceptions.length
        "
        state="empty"
      />
      <Card v-for="entry in state.entries" :key="entry.id" class="space-y-2">
        <h3 class="font-medium">
          {{ entry.title }} · {{ entry.kind === 'interim' ? 'Teilrechnung' : 'Schlussrechnung' }}
        </h3>
        <p>{{ statuses[entry.state] }} · Vertrag {{ entry.contract_version }} · {{ entry.invoice_number }}</p>
        <p>
          {{ money(entry.gross_amount, entry.currency) }} abzüglich
          {{ money(entry.credit_amount, entry.currency) }} · Fällig {{ invoiceDate(entry.due_on) }}
        </p>
        <strong>{{ money(entry.amount, entry.currency) }}</strong>
        <p>{{ entry.note }}</p>
        <p v-for="credit in entry.credits" :key="credit.payment_id">
          {{ credit.invoice_number }} · {{ money(credit.amount, entry.currency) }}
        </p>
        <Button
          v-if="!state.staff && canSubmit && entry.state === 'ready'"
          @click="select('submit', entry.id)"
          >{{ labels.submit }}</Button
        >
        <Button
          v-if="state.staff && (entry.state === 'ready' || entry.state === 'stale')"
          variant="outline"
          @click="select('revoke', entry.id)"
          >{{ labels.revoke }}</Button
        >
      </Card>
      <Card v-for="entry in state.exceptions" :key="entry.id" class="space-y-2">
        <h3 class="font-medium">{{ entry.title }} · Ausnahme</h3>
        <p>
          {{ money(entry.amount, entry.currency) }} · Fällig {{ invoiceDate(entry.due_on) }} · Vertrag
          {{ entry.contract_version }}
        </p>
        <Button v-if="canSubmit" @click="select('exception', entry.id)">{{ labels.exception }}</Button>
      </Card>
      <Card v-for="entry in state.adjustments.entries" :key="entry.id" class="space-y-2">
        <h3 class="font-medium">{{ entry.title }} · Korrektur</h3>
        <p>
          {{ statuses[entry.state] }} · Fällig {{ invoiceDate(entry.due_on) }} · Vertrag
          {{ entry.contract_version }}
        </p>
        <p>
          Geprüft {{ money(entry.reviewed_total, entry.currency) }} · Angerechnet
          {{ money(entry.credited, entry.currency) }} · Saldo {{ money(entry.balance, entry.currency) }}
        </p>
        <p>
          Zurückgezahlt {{ money(entry.repaid, entry.currency) }} · Offen
          {{ money(entry.outstanding, entry.currency) }}
        </p>
        <p>{{ entry.note }}</p>
        <p v-if="entry.dispute_note">{{ entry.dispute_note }}</p>
        <p v-if="entry.withdrawal_note">{{ entry.withdrawal_note }}</p>
        <p v-for="credit in entry.credits" :key="credit.payment_id">
          {{ credit.invoice_number }} · {{ money(credit.amount, entry.currency) }}
        </p>
        <div v-for="payment in entry.repayments" :key="payment.id">
          <p>
            {{ invoiceDate(payment.received_on) }} · {{ money(payment.amount, entry.currency) }} ·
            {{ payment.reference }}
          </p>
          <p v-if="payment.voided_at">Storniert · {{ payment.void_note }}</p>
          <Button v-else-if="state.canCorrect" variant="outline" @click="select('void', payment.id)">{{
            labels.void
          }}</Button>
        </div>
        <template v-if="!state.staff && entry.state === 'proposed'"
          ><Button @click="select('acknowledge', entry.id)">{{ labels.acknowledge }}</Button
          ><Button variant="outline" @click="select('dispute', entry.id)">{{
            labels.dispute
          }}</Button></template
        >
        <Button
          v-if="state.canCorrect && entry.state === 'acknowledged'"
          @click="select('repayment', entry.id)"
          >{{ labels.repayment }}</Button
        >
        <Button
          v-if="state.canCorrect && entry.state !== 'withdrawn' && !entry.repaid"
          variant="outline"
          @click="select('withdraw', entry.id)"
          >{{ labels.withdraw }}</Button
        >
      </Card>
    </div>
  </PanelDrawer>
</template>
