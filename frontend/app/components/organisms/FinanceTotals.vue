<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import Card from '~/components/ui/Card.vue'
import { money, type FinanceOverview } from '~/lib/finance'

defineProps<{ overview: FinanceOverview }>()
const names = { invoiced: 'In Rechnung gestellt', paid: 'Bezahlt', outstanding: 'Ausstehend' } as const
</script>
<template>
  <section class="space-y-3" aria-label="Gesamtsummen je Währung">
    <Card v-for="group in overview.totals" :key="group.currency">
      <h3 class="mb-4 text-sm font-medium text-muted-foreground">Gesamt · {{ group.currency }}</h3>
      <dl class="grid gap-4 md:grid-cols-3">
        <div v-for="(label, field) in names" :key="field">
          <dt class="text-sm text-muted-foreground">{{ label }}</dt>
          <dd
            class="mt-1 text-xl font-semibold tabular-nums wrap-anywhere"
            :class="{ 'text-primary': field === 'outstanding' }"
          >
            {{ money(group[field], group.currency) }}
          </dd>
        </div>
      </dl>
    </Card>
    <p v-if="overview.totals.length" class="text-xs text-muted-foreground">
      Die Summen berücksichtigen alle Zeiträume und bleiben beim Filtern unverändert.
    </p>
    <Disclosure v-if="overview.months.length" trigger-class="text-sm font-medium" label="Monatsübersicht">
      <ul class="mt-3 divide-y">
        <li
          v-for="group in overview.months"
          :key="group.month + group.currency"
          class="grid gap-2 py-3 text-sm sm:grid-cols-4"
        >
          <strong>{{ group.month.split('-').reverse().join('.') }} · {{ group.currency }}</strong>
          <div v-for="(label, field) in names" :key="field">
            <p class="text-xs text-muted-foreground">{{ label }}</p>
            {{ money(group[field], group.currency) }}
          </div>
        </li>
      </ul>
    </Disclosure>
  </section>
</template>
