<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { computed, ref, reactive, watch } from 'vue'
import { DateTime } from 'luxon'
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
import { saveBlob } from '~/lib/document-download'
import ExportButton from '~/components/atoms/ExportButton.vue'
import PanelDrawer from '~/components/molecules/PanelDrawer.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Button from '~/components/ui/Button.vue'
const labels = {
  customer_credit: 'Kundengutschrift',
  customer_refund: 'Kundenerstattung',
  lecturer_repayment: 'Honorarrückzahlung',
  expense_reimbursement: 'Auslagenerstattung',
}
const open = ref(false),
  limit = ref(20),
  now = DateTime.utc()
const period = reactive({ p_from: now.startOf('month').toISODate()!, p_to: now.toISODate()! })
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
function close() {
  if (!busy.value) open.value = false
}
</script>
<template>
  <Button variant="outline" @click="open = true">Abrechnungsjournal</Button>
  <PanelDrawer :open="open" title="Abrechnungsjournal" @update:open="close">
    <AsyncState v-if="!data" :state="state" @retry="retry++" />
    <template v-else>
      <form class="space-y-3 text-sm" @submit.prevent="execute()">
        <fieldset :disabled="busy" class="space-y-2">
          <label class="block">Von<Input type="date" v-model="period.p_from" required /></label>
          <label class="block">Bis<Input type="date" v-model="period.p_to" required /></label>
          <p v-if="!valid">Bitte einen Zeitraum mit höchstens 366 Tagen wählen.</p>
          <label class="block"
            >Vorgang<Select v-model="filter.kind"
              ><option value="">Alle</option>
              <option v-for="k in settlementJournalKind.options" :key="k" :value="k">
                {{ labels[k] }}
              </option></Select
            ></label
          >
          <label class="block"
            >Währung<Select v-model="filter.currency"
              ><option value="">Alle</option>
              <option v-for="c in financeCurrencies" :key="c">{{ c }}</option></Select
            ></label
          >
          <label class="block"
            >Buchung<Select v-model="filter.posting"
              ><option value="">Alle</option>
              <option value="recorded">Erfasst</option>
              <option value="reversed">Storniert</option></Select
            ></label
          >
          <div class="flex flex-wrap gap-2">
            <Button type="submit" :disabled="!valid || busy">Vorschau</Button>
            <ExportButton format="json" :disabled="!valid || busy" @click="execute('json')"
              >JSON</ExportButton
            >
            <ExportButton format="csv" :disabled="!valid || busy" @click="execute('csv')">CSV</ExportButton>
            <ExportButton format="csv" :disabled="!valid || busy" @click="execute('totals_csv')"
              >Summen als CSV</ExportButton
            >
          </div>
        </fieldset>
        <Alert v-if="error" tone="destructive"
          >Journal nicht verfügbar. Bitte Zeitraum und Zugriff prüfen.</Alert
        >
      </form>
      <section v-if="report" class="mt-4 space-y-3 text-sm">
        <p role="status">
          {{ report.items.length }} Buchungen · {{ invoiceDate(report.from) }} – {{ invoiceDate(report.to) }}
        </p>
        <div v-for="row in report.totals" :key="row.kind + row.currency" class="rounded-lg border p-3">
          <h3 class="font-semibold">{{ labels[row.kind] }}</h3>
          <p>
            Erfasst {{ money(row.recorded, row.currency) }} · Storniert
            {{ money(row.reversed, row.currency) }}
          </p>
          <p>Saldo {{ money(row.net, row.currency) }}</p>
        </div>
        <article
          v-for="row in report.items.slice(0, limit)"
          :key="row.kind + row.id + row.reverses_id"
          class="border-t pt-2 wrap-anywhere"
        >
          <h3 class="font-medium">{{ labels[row.kind] }} · {{ invoiceDate(row.effective_on) }}</h3>
          <p>{{ row.reverses_id ? 'Storniert' : 'Erfasst' }} · {{ money(row.amount, row.currency) }}</p>
          <p>{{ row.reference }}</p>
          <Disclosure trigger-class="text-muted-foreground" label="Buchungsdetails">
            <p>Vorgang {{ row.subject_id }}</p>
            <p>Buchung {{ row.id }}</p>
            <p v-if="row.reverses_id">Storno zu {{ row.reverses_id }}</p>
            <p>{{ new Date(row.recorded_at).toLocaleString('de-DE') }}</p>
          </Disclosure>
        </article>
        <Button v-if="limit < report.items.length" variant="outline" @click="limit += 20"
          >Mehr anzeigen</Button
        >
      </section>
    </template>
  </PanelDrawer>
</template>
