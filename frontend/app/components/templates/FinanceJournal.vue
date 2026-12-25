<script setup lang="ts">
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
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FinanceExportMenu, { type FinanceExportOption } from '~/components/molecules/FinanceExportMenu.vue'
const labels = {
  customer_credit: 'Kundengutschrift',
  customer_refund: 'Kundenerstattung',
  lecturer_repayment: 'Honorarrückzahlung',
  expense_reimbursement: 'Auslagenerstattung',
}
const kindItems = computed(() => [
  selectItem('Alle', ''),
  ...settlementJournalKind.options.map((k) => selectItem(labels[k], k)),
])
const currencyItems = computed(() => [
  selectItem('Alle', ''),
  ...financeCurrencies.map((c) => selectItem(c, c)),
])
const postingItems = [
  selectItem('Alle', ''),
  selectItem('Erfasst', 'recorded'),
  selectItem('Storniert', 'reversed'),
]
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
function setKind(value: unknown) {
  const raw = fromSelectValue(value)
  filter.kind = settlementJournalKind.options.find((k) => k === raw) ?? ''
}
function setCurrency(value: unknown) {
  const raw = fromSelectValue(value)
  filter.currency = financeCurrencies.find((c) => c === raw) ?? ''
}
function setPosting(value: unknown) {
  const raw = fromSelectValue(value)
  filter.posting = raw === 'recorded' || raw === 'reversed' ? raw : ''
}
function close() {
  if (!busy.value) open.value = false
}
</script>
<template>
  <UButton
    color="primary"
    variant="soft"
    class="rounded-full ring-1 ring-inset ring-primary/25"
    @click="open = true"
  >
    Abrechnungsjournal
  </UButton>
  <UModal
    :open="open"
    title="Abrechnungsjournal"
    description="Buchungseinträge, Status und Korrekturen der Abrechnung prüfen."
    :dismissible="!busy"
    :ui="{
      content: 'max-h-[min(92dvh,56rem)] w-[min(58rem,calc(100%-2rem))] max-w-none',
      body: 'min-h-0 flex-1 overflow-y-auto',
    }"
    @update:open="!$event && close()"
  >
    <template #body>
      <AsyncState v-if="!data" :state="state" @retry="retry++" />
      <template v-else>
        <form class="space-y-3 text-sm" @submit.prevent="execute()">
          <fieldset :disabled="busy" class="space-y-2">
            <div class="flex flex-wrap gap-2" role="group" aria-label="Zeitraum-Schnellauswahl">
              <UButton
                type="button"
                color="neutral"
                variant="outline"
                size="sm"
                class="rounded-full"
                @click="applyPreset('this_month')"
              >
                Diesen Monat
              </UButton>
              <UButton
                type="button"
                color="neutral"
                variant="outline"
                size="sm"
                class="rounded-full"
                @click="applyPreset('last_month')"
              >
                Letzter Monat
              </UButton>
              <UButton
                type="button"
                color="neutral"
                variant="outline"
                size="sm"
                class="rounded-full"
                @click="applyPreset('last_90')"
              >
                Letzte 90 Tage
              </UButton>
              <UButton
                type="button"
                color="neutral"
                variant="outline"
                size="sm"
                class="rounded-full"
                @click="applyPreset('this_year')"
              >
                Dieses Jahr
              </UButton>
            </div>
            <label class="grid gap-1 font-medium"
              >Von<UInput v-model="period.p_from" type="date" required
            /></label>
            <label class="grid gap-1 font-medium"
              >Bis<UInput v-model="period.p_to" type="date" required
            /></label>
            <UAlert
              v-if="!valid"
              color="warning"
              variant="soft"
              role="status"
              title="Bitte einen Zeitraum mit höchstens 366 Tagen wählen."
            />
            <label class="grid gap-1 font-medium"
              >Vorgang<USelect
                :model-value="toSelectValue(filter.kind)"
                :items="kindItems"
                value-key="value"
                label-key="label"
                @update:model-value="setKind"
            /></label>
            <label class="grid gap-1 font-medium"
              >Währung<USelect
                :model-value="toSelectValue(filter.currency)"
                :items="currencyItems"
                value-key="value"
                label-key="label"
                @update:model-value="setCurrency"
            /></label>
            <label class="grid gap-1 font-medium"
              >Buchung<USelect
                :model-value="toSelectValue(filter.posting)"
                :items="postingItems"
                value-key="value"
                label-key="label"
                @update:model-value="setPosting"
            /></label>
            <div class="flex flex-wrap gap-2 pt-1">
              <UButton
                type="submit"
                color="primary"
                variant="solid"
                class="rounded-full"
                :disabled="!valid || busy"
              >
                Vorschau
              </UButton>
              <FinanceExportMenu
                :options="['csv', 'summary-csv', 'json']"
                :disabled="!valid || busy"
                @select="onExportSelect"
              />
            </div>
          </fieldset>
          <UAlert
            v-if="error"
            color="error"
            variant="soft"
            role="alert"
            title="Journal nicht verfügbar. Bitte Zeitraum und Zugriff prüfen."
          />
        </form>
        <section v-if="report" class="mt-4 space-y-3 text-sm">
          <UAlert
            color="info"
            variant="soft"
            role="status"
            class="tabular-nums"
            :title="`${report.items.length} Buchungen · ${invoiceDate(report.from)} – ${invoiceDate(report.to)}`"
          />
          <UCard
            v-for="row in report.totals"
            :key="row.kind + row.currency"
            :class="[portalCardClass({ accent: 'yellow' }), 'rounded-xl tabular-nums']"
            :ui="{ body: 'space-y-1 p-3.5' }"
          >
            <h3 class="font-display font-semibold tracking-tight">{{ labels[row.kind] }}</h3>
            <p>
              Erfasst {{ money(row.recorded, row.currency) }} · Storniert
              {{ money(row.reversed, row.currency) }}
            </p>
            <p class="font-medium">Saldo {{ money(row.net, row.currency) }}</p>
          </UCard>
          <article
            v-for="row in report.items.slice(0, limit)"
            :key="row.kind + row.id + row.reverses_id"
            class="list-row-virtual space-y-1.5 border-t border-hairline/80 pt-3 wrap-anywhere"
          >
            <div class="flex flex-wrap items-center gap-2">
              <h3 class="font-medium">{{ labels[row.kind] }} · {{ invoiceDate(row.effective_on) }}</h3>
              <UBadge :color="row.reverses_id ? 'warning' : 'success'" variant="soft">{{
                row.reverses_id ? 'Storniert' : 'Erfasst'
              }}</UBadge>
            </div>
            <p class="font-medium tabular-nums">{{ money(row.amount, row.currency) }}</p>
            <p class="text-muted">{{ row.reference }}</p>
            <PortalDisclosure trigger-class="text-muted" label="Buchungsdetails">
              <p>Vorgang {{ row.subject_id }}</p>
              <p>Buchung {{ row.id }}</p>
              <p v-if="row.reverses_id">Storno zu {{ row.reverses_id }}</p>
              <p>{{ formatDateTimeDe(row.recorded_at) }}</p>
            </PortalDisclosure>
          </article>
          <InfiniteSentinel v-if="limit < report.items.length" @visible="limit += 20" />
        </section>
      </template>
    </template>
  </UModal>
</template>
