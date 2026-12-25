<script setup lang="ts">
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { PersonalMonth } from '~/lib/dashboard-month'
import { money } from '~/lib/finance'
import { getNumberFormatter } from '~/lib/format-cache'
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
      <span class="text-xs text-muted">{{ report.zone }}</span>
    </header>
    <AsyncState
      v-if="!report.amounts.length"
      state="empty"
      icon="i-lucide-wallet"
      :title="report.hours > 0 ? 'Beträge stehen noch aus' : 'Noch keine Beträge'"
      :message="
        report.hours > 0
          ? 'Für die geplanten Unterrichtsstunden sind noch keine Beträge erfasst.'
          : 'Für diesen Monat sind noch keine Beträge erfasst.'
      "
    >
      <template #actions>
        <UButton
          to="/calendar"
          color="primary"
          variant="soft"
          size="sm"
          icon="i-lucide-calendar-days"
          class="rounded-full"
          >Kalender öffnen</UButton
        >
      </template>
    </AsyncState>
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
      <span class="text-xs text-muted"
        >Honorare netto. Zahlungen nach Eingangsdatum, einschließlich Erstattungen.</span
      >
      <UButton color="neutral" variant="outline" size="sm" class="rounded-full" to="/finance/analytics">
        Zur Monatsauswertung
      </UButton>
    </footer>
  </section>
</template>
