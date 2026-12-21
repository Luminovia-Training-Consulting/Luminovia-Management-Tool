<script setup lang="ts">
import FinanceWorksheet from '~/components/organisms/FinanceWorksheet.vue'
import type { WorksheetSummary } from '~/lib/finance-worksheet'
import { computed, ref, watch } from 'vue'
import { useScopedAction } from '~/composables/useScopedAction'
import { financeGuard } from '~/lib/finance-actions'
import { money, invoiceDate, type FinanceMode } from '~/lib/finance'
import {
  financeReviews,
  reviewTerms,
  saveReview,
  companyResolved,
  approvalPayload,
  reviewReasons,
  type ReviewTab,
  type Decision,
} from '~/lib/finance-review'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PanelDrawer from '~/components/molecules/PanelDrawer.vue'
import Card from '~/components/ui/Card.vue'
import Input from '~/components/ui/Input.vue'
import Button from '~/components/ui/Button.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Select from '~/components/ui/Select.vue'

const props = defineProps<{ mode: FinanceMode; linked?: unknown }>()
const emit = defineEmits<{ clear: []; editing: [value: boolean] }>()
const tabs = {
  personal: 'Meine Klärungen',
  staff: 'Offene Prüfungen',
  approved: 'Freigegebene Ausnahmen',
  company: 'Kundenreklamationen',
} as const
const actions = {
  request: 'Prüfung anfragen',
  resolve: 'Prüfung dokumentieren',
  approve: 'Ausnahme freigeben',
  revoke: 'Freigabe widerrufen',
  company: 'Reklamation abschließen',
}
const tab = ref<ReviewTab>(),
  decision = ref<Decision>(),
  title = ref(''),
  saved = ref('')
watch(
  [() => props.mode, () => props.linked],
  () => {
    tab.value = props.linked === undefined ? undefined : 'staff'
  },
  { immediate: true, flush: 'sync' },
)
const { data, state, retry, busy, error, run } = useScopedAction(
  () => (tab.value ? JSON.stringify([tab.value, props.linked]) : undefined),
  async (rpc, ctx) => ({ queue: await financeReviews(ctx, rpc, tab.value!, props.linked), ctx }),
)
watch([decision, busy], () => emit('editing', !!decision.value || busy.value))
const queue = computed(() => data.value?.queue)
watch(
  data,
  () => {
    decision.value = undefined
  },
  { flush: 'sync' },
)
const {
  data: terms,
  state: termsState,
  retry: retryTerms,
} = useScopedAction(
  () =>
    decision.value?.action === 'approve' || decision.value?.action === 'revoke'
      ? decision.value.id
      : undefined,
  (rpc) => reviewTerms(rpc, decision.value!.id),
)
watch(terms, (value) => {
  const d = decision.value
  if (!d || !value) return
  if (value.active) d.action = 'revoke'
  else if (value.contracts.length === 1) d.contract = value.contracts[0]!.id
})
function start(action: Decision['action'], id: string, name: string) {
  title.value = name
  error.value = saved.value = ''
  decision.value = { action, id, note: '', amount: '', contract: '', due: '' }
}
function toggle(next: ReviewTab) {
  saved.value = ''
  tab.value = next === tab.value ? undefined : next
}
const attachment = ref<WorksheetSummary>()
watch(
  decision,
  () => {
    attachment.value = undefined
  },
  { flush: 'sync' },
)
const worksheetCurrency = computed(() =>
  queue.value?.tab === 'staff' &&
  (decision.value?.action === 'resolve' || decision.value?.action === 'approve')
    ? queue.value.rows.find((r) => r.id === decision.value?.id)?.currency
    : undefined,
)
const note = computed(() =>
  [decision.value?.note.trim(), worksheetCurrency.value ? attachment.value?.text : undefined]
    .filter(Boolean)
    .join('\n\n'),
)
const allowed = computed(() => {
  const d = decision.value
  if (!d || busy.value) return false
  if (d.action === 'request') return true
  if (d.note.trim().length < 10 || note.value.length > 1000) return false
  if (d.action === 'revoke') return !!terms.value?.active
  if (d.action === 'approve') {
    if (!terms.value) return false
    try {
      approvalPayload(terms.value, d)
      return true
    } catch {
      return false
    }
  }
  return true
})
function submit() {
  if (!allowed.value || !decision.value) return
  const d = { ...decision.value, note: note.value },
    options = terms.value
  void run(
    async (rpc, current, key) => {
      await financeGuard(current.ctx, props.mode, props.mode === 'personal')
      await saveReview(rpc, current.queue, d, key, options)
    },
    () => {
      saved.value = 'Vorgang gespeichert.'
      retry.value++
    },
  )
}
function close() {
  if (!busy.value) decision.value = undefined
}
</script>
<template>
  <section class="space-y-3" aria-label="Abrechnungsprüfung">
    <div class="flex flex-wrap gap-2">
      <Button v-if="linked !== undefined" variant="outline" @click="emit('clear')"
        >Einzelprüfung schließen</Button
      >
      <template v-else>
        <Button
          v-for="key in (mode === 'staff' ? ['staff', 'approved', 'company'] : ['personal']) as ReviewTab[]"
          :key="key"
          variant="outline"
          :aria-pressed="tab === key"
          :disabled="busy"
          @click="toggle(key)"
          >{{ tabs[key] }}</Button
        >
      </template>
    </div>
    <p v-if="saved" role="status">{{ saved }}</p>
    <Card v-if="tab" class="space-y-3 p-4">
      <header class="flex items-center justify-between gap-2">
        <h2 class="font-semibold">{{ tabs[tab] }}</h2>
        <Button size="sm" variant="ghost" :disabled="busy" @click="retry++">Aktualisieren</Button>
      </header>
      <AsyncState v-if="!queue" :state="state" @retry="retry++" />
      <p v-else-if="!queue.rows.length" class="text-muted-foreground">Keine passenden Vorgänge vorhanden.</p>
      <template v-else-if="queue.tab === 'personal'">
        <article v-for="row in queue.rows" :key="row.claim_id" class="space-y-2 border-t pt-3">
          <h3 class="font-medium">{{ row.title }}</h3>
          <p>{{ reviewReasons[row.reason] }}</p>
          <p v-if="row.review_status">
            {{ row.review_status === 'pending' ? 'Prüfung angefragt' : 'Prüfung abgeschlossen' }}
          </p>
          <Button v-else @click="start('request', row.claim_id, row.title)">Prüfung anfragen</Button>
          <p v-if="row.resolution_note" class="whitespace-pre-wrap break-words">{{ row.resolution_note }}</p>
        </article>
      </template>
      <template v-else-if="queue.tab === 'staff'">
        <article v-for="row in queue.rows" :key="row.id" class="space-y-2 border-t pt-3">
          <h3 class="font-medium">{{ row.title }} · {{ row.lecturer_name }}</h3>
          <p>
            {{ reviewReasons[row.reason] }} · Angefragt am
            {{ new Date(row.requested_at).toLocaleDateString('de-DE') }}
          </p>
          <p>Vereinbartes Honorar {{ money(row.accepted_total, row.currency) }}</p>
          <div class="flex flex-wrap gap-2">
            <Button @click="start('resolve', row.id, row.title)">Prüfung dokumentieren</Button>
            <Button
              v-if="row.reason !== 'schedule_mismatch'"
              variant="outline"
              @click="start('approve', row.id, row.title)"
              >Ausnahme prüfen</Button
            >
          </div>
        </article>
      </template>
      <template v-else-if="queue.tab === 'company'">
        <article v-for="row in queue.rows" :key="row.claim_id" class="space-y-2 border-t pt-3">
          <h3 class="font-medium">{{ row.job_title }} · {{ row.lecturer_name }}</h3>
          <p v-for="invoice in row.invoices" :key="invoice.number">
            {{ invoice.number }} · {{ invoice.status }}
          </p>
          <p v-if="!companyResolved(row)">Zuerst alle betroffenen Rechnungen stornieren oder ablehnen.</p>
          <Button :disabled="!companyResolved(row)" @click="start('company', row.claim_id, row.job_title)"
            >Reklamation abschließen</Button
          >
        </article>
      </template>
      <template v-else>
        <article v-for="row in queue.rows" :key="row.request_id" class="space-y-2 border-t pt-3">
          <h3 class="font-medium">{{ row.title }} · {{ row.lecturer_name }}</h3>
          <Button variant="outline" @click="start('revoke', row.request_id, row.title)"
            >Freigabe prüfen</Button
          >
        </article>
      </template>
    </Card>
    <PanelDrawer
      v-if="decision"
      open
      :title="actions[decision.action]"
      :description="title"
      @update:open="close"
    >
      <div class="space-y-4">
        <p v-if="decision.action === 'request'">
          Finanzen prüft diesen Auftrag. Die Anfrage erstellt keine Rechnung.
        </p>
        <template v-else>
          <template v-if="decision.action === 'approve' || decision.action === 'revoke'">
            <AsyncState v-if="!terms" :state="termsState" @retry="retryTerms++" />
            <p v-else-if="terms.active">
              Vertrag v{{ terms.active.contract_version }} ·
              {{ money(terms.active.amount, terms.currency) }} · fällig am
              {{ invoiceDate(terms.active.due_on) }}
            </p>
            <template
              v-else-if="decision.action === 'approve' && terms.can_approve && terms.contracts.length"
            >
              <label class="block"
                >Vertrag<Select v-model="decision.contract" required :disabled="busy"
                  ><option value="">Bitte wählen</option>
                  <option v-for="row in terms.contracts" :key="row.id" :value="row.id">
                    {{ row.kind === 'master' ? 'Rahmenvertrag' : 'Nachtrag' }} v{{ row.version }} ·
                    {{ new Date(row.effective_from).toLocaleDateString('de-DE') }}
                  </option></Select
                ></label
              >
              <label class="block"
                >Betrag bis {{ money(terms.maximum_amount, terms.currency)
                }}<Input v-model="decision.amount" inputmode="decimal" :disabled="busy" required
              /></label>
              <label class="block"
                >Fällig am<Input v-model="decision.due" type="date" :disabled="busy" required
              /></label>
            </template>
            <p v-else>Keine passende Freigabe verfügbar.</p>
          </template>
          <template v-if="worksheetCurrency">
            <FinanceWorksheet v-model="attachment" :currency="worksheetCurrency" :disabled="busy" />
            <p v-if="attachment" class="whitespace-pre-line">
              Anhang für die Lehrkraft<br />{{ attachment.text }}
            </p>
            <Button
              v-if="attachment && attachment.cents > 0 && decision.action === 'approve'"
              variant="outline"
              :disabled="busy"
              @click="decision.amount = (attachment.cents / 100).toFixed(2)"
              >Offenen Betrag übernehmen</Button
            >
            <p v-if="note.length > 1000" role="alert">
              Der Vermerk inklusive Anhang darf maximal 1.000 Zeichen enthalten.
            </p>
          </template>
          <p v-if="decision.action === 'resolve'">
            Die Lehrkraft kann diesen Vermerk lesen. Die Dokumentation gibt keine Rechnung frei.
          </p>
          <label class="block"
            >Begründung (mindestens 10 Zeichen)<Textarea
              v-model="decision.note"
              required
              minlength="10"
              maxlength="1000"
              :disabled="busy"
          /></label>
        </template>
        <p v-if="error" role="alert">{{ error }}</p>
        <Button @click="submit" :disabled="!allowed">{{ actions[decision.action] }}</Button>
      </div>
    </PanelDrawer>
  </section>
</template>
