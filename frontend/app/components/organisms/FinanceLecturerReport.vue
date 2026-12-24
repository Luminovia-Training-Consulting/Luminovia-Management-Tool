<script setup lang="ts">
import { computed, ref } from 'vue'
import { money } from '~/lib/finance'
import { getDateTimeFormatter } from '~/lib/format-cache'
import { monthLabel, type ChartSeries } from '~/lib/finance-charts'
import {
  lecturerCurrencies,
  lecturerMeasures,
  lecturerMonthValues,
  type LecturerMeasure,
} from '~/lib/finance-lecturer'
import type { StaffLecturerFinanceReport } from '~/lib/finance-lecturer-schema'
import FinanceKpi from '~/components/atoms/FinanceKpi.vue'
import FinanceLineChart from '~/components/atoms/FinanceLineChart.vue'
import Card from '~/components/ui/Card.vue'
import DataTable from '~/components/ui/DataTable.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import Select from '~/components/ui/Select.vue'

const props = defineProps<{ report: StaffLecturerFinanceReport }>()
const monthFormatter = getDateTimeFormatter('de-DE', { month: 'long', year: 'numeric', timeZone: 'UTC' })
function formatMonth(value: string) {
  const key = value.slice(0, 7)
  const parsed = new Date(key + '-01T00:00:00Z')
  return Number.isNaN(parsed.getTime()) ? key : monthFormatter.format(parsed)
}
const currencies = computed(() => lecturerCurrencies(props.report.months))
const chosen = ref('')
const currency = computed(() =>
  currencies.value.includes(chosen.value) ? chosen.value : (currencies.value[0] ?? ''),
)
const fmt = (value: number | string) => money(value, currency.value as 'EUR')
const trend = computed<ChartSeries[]>(() =>
  (['confirmed_fee', 'paid', 'outstanding'] as LecturerMeasure[]).map((measure) => ({
    key: measure,
    label: lecturerMeasures[measure],
    values: lecturerMonthValues(props.report.months, currency.value, measure),
  })),
)
const labels = computed(() => props.report.months.map((month) => monthLabel(month.month)))
</script>

<template>
  <div class="space-y-4">
    <section
      v-for="entry in report.totals.currencies"
      :key="entry.currency"
      class="space-y-2"
      :aria-label="'Honorare ' + entry.currency"
    >
      <h3 class="font-display font-semibold tracking-tight">Honorare · {{ entry.currency }}</h3>
      <div class="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
        <FinanceKpi label="Bestätigt" :value="money(entry.confirmed_fee, entry.currency)" tone="blue" />
        <FinanceKpi label="Berechnet" :value="money(entry.invoiced, entry.currency)" tone="yellow" />
        <FinanceKpi label="Bezahlt" :value="money(entry.paid, entry.currency)" tone="mint" />
        <FinanceKpi label="Offen" :value="money(entry.outstanding, entry.currency)" tone="peach" />
        <FinanceKpi
          v-if="entry.gross !== null"
          label="Auftragswert"
          :value="money(entry.gross, entry.currency)"
          :hint="entry.missing_gross ? `Fehlende Auftragswerte (${entry.missing_gross})` : undefined"
          tone="lilac"
        />
        <FinanceKpi
          v-if="entry.gross !== null"
          label="Plattformanteil"
          :value="entry.platform !== null ? money(entry.platform, entry.currency) : '–'"
          tone="pink"
        />
      </div>
    </section>
    <Card v-if="currencies.length" accent="lilac" class="space-y-3 rounded-2xl">
      <div class="flex flex-wrap items-end justify-between gap-3">
        <h3 class="font-display text-base font-semibold tracking-tight">Monatsverlauf · {{ currency }}</h3>
        <label v-if="currencies.length > 1" class="grid gap-1 text-sm font-medium"
          >Währung<Select :model-value="currency" @update:model-value="chosen = $event ?? ''"
            ><option v-for="code in currencies" :key="code" :value="code">{{ code }}</option></Select
          ></label
        >
      </div>
      <FinanceLineChart
        :label="'Honorarverlauf in ' + currency"
        :labels="labels"
        :series="trend"
        :format="fmt"
      />
    </Card>
    <Disclosure label="Monatsübersicht">
      <DataTable caption="Monatsübersicht" table-class="tabular-nums">
        <thead>
          <tr>
            <th scope="col" class="px-3 py-2">Monat</th>
            <th scope="col" class="px-3 py-2 text-right">Termine</th>
            <th scope="col" class="px-3 py-2 text-right">Min.</th>
            <th scope="col" class="px-3 py-2">Währung</th>
            <th scope="col" class="px-3 py-2 text-right">Honorar</th>
            <th scope="col" class="px-3 py-2 text-right">Bezahlt</th>
            <th scope="col" class="px-3 py-2 text-right">Offen</th>
          </tr>
        </thead>
        <tbody>
          <template v-for="month in report.months" :key="month.month">
            <tr v-for="entry in month.currencies" :key="entry.currency" class="border-t border-hairline">
              <td class="px-3 py-2 font-medium">{{ formatMonth(month.month) }}</td>
              <td class="px-3 py-2 text-right">{{ month.sessions }}</td>
              <td class="px-3 py-2 text-right">{{ month.teaching_minutes }}</td>
              <td class="px-3 py-2">{{ entry.currency }}</td>
              <td class="px-3 py-2 text-right">{{ money(entry.confirmed_fee, entry.currency) }}</td>
              <td class="px-3 py-2 text-right">{{ money(entry.paid, entry.currency) }}</td>
              <td class="px-3 py-2 text-right">{{ money(entry.outstanding, entry.currency) }}</td>
            </tr>
            <tr v-if="!month.currencies.length" class="border-t border-hairline">
              <td class="px-3 py-2 font-medium">{{ formatMonth(month.month) }}</td>
              <td class="px-3 py-2 text-right">{{ month.sessions }}</td>
              <td class="px-3 py-2 text-right">{{ month.teaching_minutes }}</td>
              <td class="px-3 py-2 text-muted-foreground" colspan="4">Keine Honorare</td>
            </tr>
          </template>
        </tbody>
      </DataTable>
    </Disclosure>
    <Disclosure label="Berechnungsgrundlage">
      <p class="space-y-1 text-sm text-muted-foreground">
        Grundlagen: Honorare zählen im Monat der Termine, Beträge werden je Währung ohne Umrechnung
        ausgewiesen. „Berechnet“ sind eingereichte Rechnungen, „Bezahlt“ erfasste Zahlungen abzüglich
        Rückzahlungen, „Offen“ die Differenz zum bestätigten Honorar. Zeitzone {{ report.time_zone }}.
        <template v-if="report.can_gross"
          >Auftragswert und Plattformanteil stammen aus den hinterlegten Auftragspreisen.</template
        >
      </p>
    </Disclosure>
  </div>
</template>
