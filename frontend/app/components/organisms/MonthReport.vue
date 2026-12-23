<script setup lang="ts">
import type { PersonalMonth } from '~/lib/dashboard-month'
import { money } from '~/lib/finance'
import { getNumberFormatter } from '~/lib/format-cache'
import Button from '~/components/ui/Button.vue'
defineProps<{ report: PersonalMonth }>()
const hours = getNumberFormatter('de-DE', { maximumFractionDigits: 2 })
const tones = ['tone-lilac', 'tone-blue', 'tone-mint'] as const
</script>
<template>
  <section class="grid min-w-0 gap-4 text-sm">
    <header class="flex flex-wrap items-baseline justify-between gap-2">
      <h3 class="font-display text-base font-semibold tracking-tight">
        {{ report.label }} · {{ hours.format(report.hours) }} Stunden Unterricht
      </h3>
      <span class="text-xs text-muted-foreground">{{ report.zone }}</span>
    </header>
    <p v-if="!report.amounts.length" class="text-muted-foreground">
      Für diesen Monat sind noch keine Beträge erfasst.
    </p>
    <dl v-for="amount in report.amounts" :key="amount.code" class="grid gap-3 sm:grid-cols-3">
      <div
        v-for="(row, index) in [
          { label: 'Bisheriges Honorar', amount: amount.earned },
          { label: 'Noch geplant', amount: amount.forecast },
          { label: 'Zahlungseingänge', amount: amount.paid },
        ]"
        :key="row.label"
        :class="tones[index]"
        class="grid gap-1 rounded-xl border border-tone/25 surface-tone p-3"
      >
        <dt class="text-xs font-semibold text-tone">{{ row.label }}</dt>
        <dd class="font-display text-xl font-bold tracking-tight tabular-nums">
          {{ row.amount === null ? 'Keine Angabe' : money(row.amount, amount.code) }}
        </dd>
      </div>
    </dl>
    <footer class="flex flex-wrap items-center justify-between gap-2">
      <span class="text-xs text-muted-foreground"
        >Honorare netto. Zahlungen nach Eingangsdatum, einschließlich Erstattungen.</span
      >
      <Button as-child variant="outline" shape="pill" size="sm"
        ><NuxtLink to="/finance/analytics">Zur Monatsauswertung</NuxtLink></Button
      >
    </footer>
  </section>
</template>
