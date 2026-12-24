<script setup lang="ts">
import { money } from '~/lib/finance'
import type { AnalyticsCurrency, AnalyticsReport } from '~/lib/finance-report-schema'
import { portalCardClass } from '~/lib/tones'

type MonthRow = AnalyticsReport['months'][number] & {
  amounts: AnalyticsReport['months'][number]['currencies'][AnalyticsCurrency]
}

defineProps<{
  months: MonthRow[]
  timeZone: string
  currency: AnalyticsCurrency
}>()

const measures = {
  past_net: 'Honorar bisher',
  future_net: 'Honorar geplant',
  past_gross: 'Auftragswert bisher',
  future_gross: 'Auftragswert geplant',
  known_platform_margin: 'Bekannte Marge',
  lecturer_cash: 'Honorarzahlungen',
  customer_cash: 'Kundenzahlungen',
}
</script>
<template>
  <p class="text-sm text-muted-foreground">
    Zeitzone {{ timeZone }} · Beträge in {{ currency }} ohne Umrechnung
  </p>
  <div class="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
    <UCard
      v-for="month in months"
      :key="month.month"
      :class="portalCardClass({ accent: 'lilac' })"
      :ui="{ body: 'space-y-2' }"
    >
      <h3 class="font-semibold">{{ month.month.slice(5, 7) }} / {{ month.month.slice(0, 4) }}</h3>
      <p v-if="month.history">
        {{ month.past_assignments }} bisherige Aufträge · {{ month.past_minutes }} Min.
      </p>
      <p v-if="month.forecast">
        {{ month.future_assignments }} geplante Aufträge · {{ month.future_minutes }} Min.
      </p>
      <p v-if="month.open_positions !== null">{{ month.open_positions }} offene Stellen</p>
      <dl v-if="month.amounts" class="space-y-1 border-t pt-2 text-sm">
        <template v-for="(label, key) in measures" :key="key"
          ><div v-if="month.amounts[key] != null" class="flex flex-wrap justify-between gap-1">
            <dt class="text-muted-foreground">{{ label }}</dt>
            <dd class="tabular-nums">{{ money(month.amounts[key]!, currency) }}</dd>
          </div></template
        >
      </dl>
      <p v-if="month.amounts?.missing_gross" class="text-sm">
        Unvollständige Auftragswerte ({{ month.amounts.missing_gross }})
      </p>
    </UCard>
  </div>
</template>
