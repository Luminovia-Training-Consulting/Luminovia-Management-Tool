<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import Card from '~/components/ui/Card.vue'
import { money, type FinanceOverview } from '~/lib/finance'

defineProps<{ overview: FinanceOverview }>()
const names = { invoiced: 'In Rechnung gestellt', paid: 'Bezahlt', outstanding: 'Ausstehend' } as const
const tiles = { invoiced: 'tone-blue', paid: 'tone-mint', outstanding: 'tone-peach' } as const
</script>
<template>
  <section class="space-y-3" aria-label="Gesamtsummen je Währung">
    <Card v-for="group in overview.totals" :key="group.currency" accent="yellow" class="rounded-2xl">
      <h3 class="mb-4 text-xs font-semibold tracking-[0.14em] text-muted-foreground uppercase">
        Gesamt · {{ group.currency }}
      </h3>
      <dl class="grid gap-3 md:grid-cols-3">
        <div
          v-for="(label, field) in names"
          :key="field"
          :class="tiles[field]"
          class="rounded-xl border border-tone/25 surface-tone px-4 py-3"
        >
          <dt class="text-sm font-medium text-tone">{{ label }}</dt>
          <dd class="mt-1 font-display text-2xl font-bold tracking-tight tabular-nums wrap-anywhere">
            {{ money(group[field], group.currency) }}
          </dd>
        </div>
      </dl>
    </Card>
    <p v-if="overview.totals.length" class="text-xs text-muted-foreground">
      Die Summen berücksichtigen alle Zeiträume und bleiben beim Filtern unverändert.
    </p>
    <Disclosure v-if="overview.months.length" trigger-class="text-sm font-medium" label="Monatsübersicht">
      <ul class="mt-3 divide-y divide-hairline">
        <li
          v-for="group in overview.months"
          :key="group.month + group.currency"
          class="grid gap-2 py-3 text-sm tabular-nums sm:grid-cols-4"
        >
          <strong>{{ group.month.split('-').reverse().join('.') }} · {{ group.currency }}</strong>
          <div v-for="(label, field) in names" :key="field" class="tabular-nums">
            <p class="text-xs text-muted-foreground">{{ label }}</p>
            {{ money(group[field], group.currency) }}
          </div>
        </li>
      </ul>
    </Disclosure>
  </section>
</template>
