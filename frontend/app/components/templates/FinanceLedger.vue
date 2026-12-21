<script setup lang="ts">
import FinanceJournal from '~/components/templates/FinanceJournal.vue'
import { ref, shallowRef, onMounted, onScopeDispose } from 'vue'
import { RouterLink } from 'vue-router'
import { useRoute, useRouter, useRuntimeConfig } from '#app'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { downloadVersion } from '~/lib/document-download'
import { requestKey, type Attempt } from '~/lib/finance-actions'
import { financeError, invoiceDate, type FinanceError, money } from '~/lib/finance'
import { ledgerPage, ledgerSources, ledgerExport } from '~/lib/finance-ledger'
import { linkedSettlement } from '~/lib/finance-settlement'
import type {
  SettlementInvoice,
  CustomerSettlement,
  LedgerRow,
  AccountingRequestSource,
} from '~/lib/finance-ledger-schema'
import type { FinanceRequest, FinanceScope } from '~/lib/finance-routes'
import { downloadAccounting } from '~/lib/finance-csv'
import { accountingAccessSchema } from '~/lib/finance-ledger-schema'
import FinanceSettlement from '~/components/templates/FinanceSettlement.vue'
import FinanceSpending from '~/components/organisms/FinanceSpending.vue'
import Select from '~/components/ui/Select.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ request: FinanceRequest; scope: FinanceScope; exportsOnly: boolean }>()
const client = usePortal(),
  { session } = usePortalAuth(),
  config = useRuntimeConfig().public
const controller = new AbortController()
onScopeDispose(() => controller.abort())
const busy = ref(false),
  failure = ref<FinanceError>(),
  search = ref(''),
  applied = ref('')
const sources = ref<AccountingRequestSource[]>([]),
  source = ref<AccountingRequestSource>()
const rows = shallowRef<LedgerRow[]>([]),
  more = ref(false),
  selected = ref<string[]>([])
const labels = {
  own: 'Meine Rechnungen',
  company: 'Firmenrechnungen',
  customer: 'Kundenrechnungen',
  lecturer_all: 'Dozentenrechnungen',
}
const statuses = {
  submitted: 'Eingereicht',
  approved: 'Freigegeben',
  paid: 'Bezahlt',
  rejected: 'Abgelehnt',
  cancelled: 'Storniert',
  registered: 'Erfasst',
  partially_paid: 'Teilbezahlt',
}
const success = ref(''),
  errorText = ref('')
const canJournal = ref(false)
const manager = ref(false)
const route = useRoute(),
  router = useRouter()
const panel = shallowRef<SettlementInvoice | 'new'>()
const initial = shallowRef<CustomerSettlement>()
const linked = props.scope === 'staff' && !props.exportsOnly && route.query.customerInvoice !== undefined
function closePanel() {
  panel.value = undefined
  if (linked) void router.replace({ query: { ...route.query, customerInvoice: undefined }, hash: route.hash })
}
const saved = ref(false)
function savedCustomer() {
  closePanel()
  if (linked) return
  saved.value = true
  void load()
}
function denied() {
  panel.value = undefined
  manager.value = false
  failure.value = 'denied'
  rows.value = []
}
let attempt: Attempt | undefined
async function load(append = false) {
  if (busy.value) return
  busy.value = true
  failure.value = undefined
  errorText.value = ''
  success.value = ''
  if (!append) {
    rows.value = []
    selected.value = []
    more.value = false
    applied.value = search.value.trim()
  }
  try {
    if (!append) {
      const rights = accountingAccessSchema.parse(await props.request('accounting_access'))
      canJournal.value =
        props.scope === 'staff' && (rights.can_manage_customer_invoices || rights.can_export_all_lecturers)
      manager.value = props.scope === 'staff' && rights.can_manage_customer_invoices
      sources.value = ledgerSources(props.scope, rights)
      source.value = source.value ?? sources.value[0]
    }
    const current = source.value
    if (!current || !sources.value.includes(current)) {
      failure.value = 'denied'
      return
    }
    if (linked) {
      if (!manager.value || current !== 'customer') {
        denied()
        return
      }
      const snapshot = await linkedSettlement(props.request, route.query.customerInvoice)
      initial.value = snapshot.data
      panel.value = snapshot.invoice
      return
    }
    const result = await ledgerPage(props.request, current, applied.value, rows.value.at(-1))
    const known = new Set(rows.value.map((row) => row.id))
    if (result.items.some((item) => known.has(item.id))) throw new Error('duplicate_invoice')
    rows.value = rows.value.concat(result.items)
    more.value = result.has_more
  } catch (error) {
    failure.value = financeError(error)
    rows.value = []
    selected.value = []
    more.value = false
  } finally {
    busy.value = false
  }
}
function switchSource(value?: string) {
  const next = sources.value.find((item) => item === value)
  if (!next || busy.value) return
  source.value = next
  void load()
}
function toggle(id: string) {
  if (busy.value) return
  success.value = ''
  if (selected.value.includes(id)) selected.value = selected.value.filter((item) => item !== id)
  else if (selected.value.length < 100) selected.value.push(id)
}
async function exportSelection(format: 'csv' | 'json') {
  const current = source.value
  if (
    busy.value ||
    !current ||
    !props.exportsOnly ||
    !selected.value.length ||
    !sources.value.includes(current) ||
    !selected.value.every((id) => rows.value.some((row) => row.id === id))
  )
    return
  busy.value = true
  success.value = ''
  errorText.value = ''
  try {
    const ids = [...selected.value].sort()
    attempt = requestKey([current, ids], attempt)
    const snapshot = await ledgerExport(props.request, current, ids, attempt.key)
    controller.signal.throwIfAborted()
    if (!navigator.onLine) throw new Error('offline')
    downloadAccounting(snapshot, format)
    // Keep retries idempotent while letting a later explicit export read updated amounts.
    attempt = undefined
    success.value = 'Export erstellt · ' + snapshot.id
  } catch (error) {
    if (financeError(error) === 'denied') {
      failure.value = 'denied'
      rows.value = []
      selected.value = []
    } else errorText.value = 'Export nicht bestätigt. Bitte mit derselben Auswahl erneut versuchen.'
  } finally {
    busy.value = false
  }
}
async function pdf(row: LedgerRow) {
  if (!client || !session.value || busy.value) return
  busy.value = true
  errorText.value = ''
  try {
    await downloadVersion({
      client,
      config,
      session: session.value,
      signal: controller.signal,
      documentId: row.document_id,
      versionId: row.document_version_id,
      sha256: row.document_sha256,
      name: 'Rechnung-' + row.number + '.pdf',
    })
  } catch {
    errorText.value = 'Die geprüfte Rechnungsdatei ist nicht verfügbar.'
  } finally {
    busy.value = false
  }
}
onMounted(() => load())
</script>
<template>
  <section class="space-y-4">
    <h2 class="text-xl font-semibold">{{ exportsOnly ? 'Rechnungen exportieren' : 'Rechnungsbuch' }}</h2>
    <AsyncState v-if="linked && busy" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="load()" />
    <template v-else>
      <FinanceSettlement
        v-if="panel"
        :request="request"
        :invoice="panel === 'new' ? undefined : panel"
        :manager="manager"
        :company="scope === 'company'"
        @close="closePanel"
        :initial="initial"
        @denied="denied"
        @saved="savedCustomer"
      />
      <template v-if="!linked">
        <p v-if="saved" role="status">Buchung gespeichert.</p>
        <Button v-if="scope === 'personal' && !exportsOnly" variant="outline" as-child>
          <RouterLink to="/finance?invoice=new">Eigene Rechnung einreichen</RouterLink>
        </Button>
        <Button
          v-if="manager && source === 'customer' && !exportsOnly"
          :disabled="busy"
          @click="panel = 'new'"
          >Kundenrechnung erfassen</Button
        >
        <FinanceJournal v-if="canJournal && exportsOnly" />
        <FinanceSpending
          v-if="scope === 'company' && source === 'company'"
          :request="request"
          :exports-only="exportsOnly"
        />
        <form class="flex flex-wrap gap-2" @submit.prevent="load()">
          <Select
            v-if="sources.length > 1"
            :model-value="source"
            @update:model-value="switchSource"
            aria-label="Rechnungsart"
            class="max-w-60"
            :disabled="busy"
            ><option v-for="item in sources" :key="item" :value="item">{{ labels[item] }}</option></Select
          >
          <SearchField
            v-model="search"
            label="Rechnungen suchen"
            placeholder="Rechnungen suchen"
            maxlength="100"
            class="min-w-0 flex-1 basis-52"
            :disabled="busy"
          />
          <Button type="submit" variant="outline" :disabled="busy">Suchen</Button>
        </form>
        <Card v-if="exportsOnly" class="space-y-2">
          <p>{{ selected.length }} von maximal 100 Rechnungen ausgewählt</p>
          <p class="text-sm text-muted-foreground">
            Der Export speichert eine Momentaufnahme im System. Die Beträge verwenden die Originalwährung.
            Steueranteile sind nicht erfasst.
          </p>
          <div class="flex flex-wrap gap-2">
            <Button :disabled="busy || !selected.length" @click="exportSelection('csv')"
              >CSV exportieren</Button
            >
            <Button :disabled="busy || !selected.length" variant="outline" @click="exportSelection('json')"
              >JSON exportieren</Button
            >
          </div>
          <p role="status" class="break-words">{{ success }}</p>
        </Card>
        <p v-if="errorText" role="alert" class="text-destructive">{{ errorText }}</p>
        <Card v-for="row in rows" :key="row.id" class="space-y-2 break-words">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="min-w-0">
              <h3 class="font-semibold">{{ row.number }} · {{ statuses[row.status] }}</h3>
              <p class="text-sm text-muted-foreground">
                {{ row.organisation_name }} · {{ invoiceDate(row.issued_on) }} · Fällig
                {{ invoiceDate(row.due_on) }}
              </p>
            </div>
            <Button
              v-if="exportsOnly"
              :variant="selected.includes(row.id) ? 'default' : 'outline'"
              :aria-pressed="selected.includes(row.id)"
              :disabled="busy || (!selected.includes(row.id) && selected.length >= 100)"
              @click="toggle(row.id)"
              >{{ selected.includes(row.id) ? 'Ausgewählt' : 'Auswählen' }}</Button
            >
            <Button v-else variant="outline" :disabled="busy" @click="pdf(row)">Rechnung als PDF</Button>
          </div>
          <div class="flex flex-wrap gap-x-5 gap-y-1 text-sm tabular-nums">
            <span>Gesamt {{ money(row.recorded_total, row.currency) }}</span
            ><span>Bezahlt {{ money(row.paid_total, row.currency) }}</span
            ><strong>Offen {{ money(row.outstanding_total, row.currency) }}</strong>
          </div>
          <Button
            v-if="row.kind === 'customer_invoice' && !exportsOnly"
            variant="outline"
            :disabled="busy"
            @click="panel = row"
            >Abrechnung ansehen</Button
          >
          <details v-if="row.assignments.length || row.payments.length">
            <summary class="cursor-pointer py-2 text-sm">Aufträge und Zahlungen</summary>
            <p v-for="(job, index) in row.assignments" :key="index">
              {{ job.title }} · {{ job.customer_name }}
            </p>
            <p v-for="payment in row.payments" :key="payment.id">
              {{ payment.reference }} ·
              {{ payment.voided_at ? 'Storniert' : payment.reverses_id ? 'Rückzahlung' : 'Zahlung' }} ·
              {{ money(payment.amount, payment.currency) }}
            </p>
          </details>
        </Card>
        <AsyncState v-if="busy && !rows.length" state="loading" />
        <AsyncState v-else-if="!rows.length" state="empty" />
        <Button variant="outline" v-if="more" :disabled="busy" @click="load(true)"
          >Weitere Rechnungen laden</Button
        >
      </template>
    </template>
  </section>
</template>
