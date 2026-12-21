<script setup lang="ts">
import type { PersonalMonth } from '~/lib/dashboard-month'
import { money } from '~/lib/finance'
import Button from '~/components/ui/Button.vue'
defineProps<{ report: PersonalMonth }>()
const hours = new Intl.NumberFormat('de-DE', { maximumFractionDigits: 2 })
</script>
<template>
  <section class="grid min-w-0 gap-4 text-sm">
    <header class="flex flex-wrap items-baseline justify-between gap-2">
      <h3 class="font-semibold">{{ report.label }} · {{ hours.format(report.hours) }} Stunden Unterricht</h3>
      <span class="text-xs text-muted-foreground">{{ report.zone }}</span>
    </header>
    <p v-if="!report.amounts.length" class="text-muted-foreground">
      Für diesen Monat sind noch keine Beträge erfasst.
    </p>
    <dl v-for="amount in report.amounts" :key="amount.code" class="grid gap-3 sm:grid-cols-3">
      <div
        v-for="row in [
          { label: 'Bisheriges Honorar', amount: amount.earned },
          { label: 'Noch geplant', amount: amount.forecast },
          { label: 'Zahlungseingänge', amount: amount.paid },
        ]"
        :key="row.label"
        class="flex flex-wrap items-center justify-between gap-1 sm:grid"
      >
        <dt class="text-muted-foreground">{{ row.label }}</dt>
        <dd class="font-mono font-semibold tabular-nums">
          {{ row.amount === null ? 'Keine Angabe' : money(row.amount, amount.code) }}
        </dd>
      </div>
    </dl>
    <footer class="flex flex-wrap items-center justify-between gap-2">
      <span class="text-xs text-muted-foreground"
        >Honorare netto. Zahlungen nach Eingangsdatum, einschließlich Erstattungen.</span
      >
      <Button as-child variant="outline" size="sm"
        ><NuxtLink to="/finance/analytics">Zur Monatsauswertung</NuxtLink></Button
      >
    </footer>
  </section>
</template>
