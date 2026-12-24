<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { endOfMonth, format, startOfMonth, startOfYear, subDays, subMonths } from 'date-fns'
import { computed, ref, reactive, watch } from 'vue'
import { useScopedAction } from '~/composables/useScopedAction'
import { readJournal, journalDownload } from '~/lib/finance-journal'
import {
  settlementJournalPeriodSchema,
  settlementJournalKind,
  type SettlementJournal,
} from '../../../shared/finance/settlement-journal-schema'
import {
  filterSettlementJournal,
  type SettlementJournalFilter,
  type SettlementJournalFile,
} from '../../../shared/finance/settlement-journal'
import { invoiceDate, financeCurrencies, money } from '~/lib/finance'
import { formatDateTimeDe } from '~/lib/format-cache'
import { saveBlob } from '~/lib/document-download'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import Dialog from '~/components/ui/Dialog.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FinanceExportMenu, { type FinanceExportOption } from '~/components/molecules/FinanceExportMenu.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Button from '~/components/ui/Button.vue'
const labels = {
  customer_credit: 'Kundengutschrift',
  customer_refund: 'Kundenerstattung',
  lecturer_repayment: 'Honorarrückzahlung',
  expense_reimbursement: 'Auslagenerstattung',
}
function utcTodayAnchor(): Date {
  const current = new Date()
  return new Date(current.getUTCFullYear(), current.getUTCMonth(), current.getUTCDate(), 12)
}
const open = ref(false),
  limit = ref(20),
  now = utcTodayAnchor()
const period = reactive({ p_from: format(startOfMonth(now), 'yyyy-MM-dd'), p_to: format(now, 'yyyy-MM-dd') })
const filter = reactive<SettlementJournalFilter>({ kind: '', currency: '', posting: '' })
const valid = computed(() => settlementJournalPeriodSchema.safeParse(period).success)
const { run, state, retry, error, busy, data } = useScopedAction(
  () => (open.value ? 'journal' : undefined),
  async () => ({ report: undefined as SettlementJournal | undefined }),
)
const report = computed(() => data.value?.report && filterSettlementJournal(data.value.report, filter))
watch(period, () => {
  if (data.value) data.value = { report: undefined }
  error.value = ''
})
watch(filter, () => (limit.value = 20))
function execute(file?: SettlementJournalFile) {
  if (!valid.value || busy.value) return
  void run(
    (rpc) => readJournal(rpc, period),
    (result) => {
      data.value = { report: result }
      limit.value = 20
      if (file) {
        const { name, blob } = journalDownload(result, filter, file)
        saveBlob(blob, name)
      }
    },
  )
}
function onExportSelect(format: FinanceExportOption) {
  if (format === 'csv') execute('csv')
  else if (format === 'summary-csv') execute('totals_csv')
  else if (format === 'json') execute('json')
}
function applyPreset(preset: 'this_month' | 'last_month' | 'last_90' | 'this_year') {
  const today = utcTodayAnchor()
  if (preset === 'this_month') {
    period.p_from = format(startOfMonth(today), 'yyyy-MM-dd')
    period.p_to = format(today, 'yyyy-MM-dd')
  } else if (preset === 'last_month') {
    const prev = subMonths(startOfMonth(today), 1)
    period.p_from = format(prev, 'yyyy-MM-dd')
    period.p_to = format(endOfMonth(prev), 'yyyy-MM-dd')
  } else if (preset === 'last_90') {
    period.p_from = format(subDays(today, 89), 'yyyy-MM-dd')
    period.p_to = format(today, 'yyyy-MM-dd')
  } else {
    period.p_from = format(startOfYear(today), 'yyyy-MM-dd')
    period.p_to = format(today, 'yyyy-MM-dd')
  }
}
function close() {
  if (!busy.value) open.value = false
}
</script>
<template>
  <Button variant="tinted" shape="pill" @click="open = true">Abrechnungsjournal</Button>
  <Dialog
    :open="open"
    title="Abrechnungsjournal"
    class="max-h-[min(92dvh,56rem)] w-[min(58rem,calc(100%-2rem))]"
    @update:open="!$event && close()"
  >
    <AsyncState v-if="!data" :state="state" @retry="retry++" />
    <template v-else>
      <form class="space-y-3 text-sm" @submit.prevent="execute()">
        <fieldset :disabled="busy" class="space-y-2">
          <div class="flex flex-wrap gap-2" role="group" aria-label="Zeitraum-Schnellauswahl">
            <Button type="button" variant="outline" size="sm" shape="pill" @click="applyPreset('this_month')">
              Diesen Monat
            </Button>
            <Button type="button" variant="outline" size="sm" shape="pill" @click="applyPreset('last_month')">
              Letzter Monat
            </Button>
            <Button type="button" variant="outline" size="sm" shape="pill" @click="applyPreset('last_90')">
              Letzte 90 Tage
            </Button>
            <Button type="button" variant="outline" size="sm" shape="pill" @click="applyPreset('this_year')">
              Dieses Jahr
            </Button>
          </div>
          <label class="grid gap-1 font-medium"
            >Von<Input type="date" v-model="period.p_from" required
          /></label>
          <label class="grid gap-1 font-medium"
            >Bis<Input type="date" v-model="period.p_to" required
          /></label>
          <Alert v-if="!valid" tone="warning">Bitte einen Zeitraum mit höchstens 366 Tagen wählen.</Alert>
          <label class="grid gap-1 font-medium"
            >Vorgang<Select v-model="filter.kind"
              ><option value="">Alle</option>
              <option v-for="k in settlementJournalKind.options" :key="k" :value="k">
                {{ labels[k] }}
              </option></Select
            ></label
          >
          <label class="grid gap-1 font-medium"
            >Währung<Select v-model="filter.currency"
              ><option value="">Alle</option>
              <option v-for="c in financeCurrencies" :key="c">{{ c }}</option></Select
            ></label
          >
          <label class="grid gap-1 font-medium"
            >Buchung<Select v-model="filter.posting"
              ><option value="">Alle</option>
              <option value="recorded">Erfasst</option>
              <option value="reversed">Storniert</option></Select
            ></label
          >
          <div class="flex flex-wrap gap-2 pt-1">
            <Button type="submit" shape="pill" :disabled="!valid || busy">Vorschau</Button>
            <FinanceExportMenu
              :options="['csv', 'summary-csv', 'json']"
              :disabled="!valid || busy"
              @select="onExportSelect"
            />
          </div>
        </fieldset>
        <Alert v-if="error" tone="destructive"
          >Journal nicht verfügbar. Bitte Zeitraum und Zugriff prüfen.</Alert
        >
      </form>
      <section v-if="report" class="mt-4 space-y-3 text-sm">
        <Alert tone="info" class="tabular-nums">
          {{ report.items.length }} Buchungen · {{ invoiceDate(report.from) }} – {{ invoiceDate(report.to) }}
        </Alert>
        <Card
          v-for="row in report.totals"
          :key="row.kind + row.currency"
          accent="yellow"
          class="space-y-1 rounded-xl p-3.5 tabular-nums"
        >
          <h3 class="font-display font-semibold tracking-tight">{{ labels[row.kind] }}</h3>
          <p>
            Erfasst {{ money(row.recorded, row.currency) }} · Storniert
            {{ money(row.reversed, row.currency) }}
          </p>
          <p class="font-medium">Saldo {{ money(row.net, row.currency) }}</p>
        </Card>
        <article
          v-for="row in report.items.slice(0, limit)"
          :key="row.kind + row.id + row.reverses_id"
          class="list-row-virtual space-y-1.5 border-t border-hairline/80 pt-3 wrap-anywhere"
        >
          <div class="flex flex-wrap items-center gap-2">
            <h3 class="font-medium">{{ labels[row.kind] }} · {{ invoiceDate(row.effective_on) }}</h3>
            <Badge :variant="row.reverses_id ? 'warning' : 'success'">{{
              row.reverses_id ? 'Storniert' : 'Erfasst'
            }}</Badge>
          </div>
          <p class="font-medium tabular-nums">{{ money(row.amount, row.currency) }}</p>
          <p class="text-muted-foreground">{{ row.reference }}</p>
          <Disclosure trigger-class="text-muted-foreground" label="Buchungsdetails">
            <p>Vorgang {{ row.subject_id }}</p>
            <p>Buchung {{ row.id }}</p>
            <p v-if="row.reverses_id">Storno zu {{ row.reverses_id }}</p>
            <p>{{ formatDateTimeDe(row.recorded_at) }}</p>
          </Disclosure>
        </article>
        <InfiniteSentinel v-if="limit < report.items.length" @visible="limit += 20" />
      </section>
    </template>
  </Dialog>
</template>
