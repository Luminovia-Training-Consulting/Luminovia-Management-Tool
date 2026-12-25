<script setup lang="ts">
import FinanceKpi from '~/components/atoms/FinanceKpi.vue'
import { money } from '~/lib/finance'
import type { computeOverdueAgingAndDso, computeUnbilledBacklog } from '~/lib/finance-analytics-metrics'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  agingSummaries: ReturnType<typeof computeOverdueAgingAndDso>
  unbilledBacklog: ReturnType<typeof computeUnbilledBacklog>
}>()
</script>

<template>
  <div v-if="agingSummaries.length || unbilledBacklog.length" class="grid gap-4 lg:grid-cols-2">
    <UCard
      v-if="agingSummaries.length"
      :class="[portalCardClass({ accent: 'peach' }), 'rounded-2xl']"
      :ui="{ body: 'space-y-3 p-4' }"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="font-display text-sm font-semibold tracking-tight">
          Fälligkeiten &amp; DSO (geladene Rechnungen)
        </h3>
        <UBadge
          v-if="agingSummaries[0]?.dsoDays !== null"
          color="neutral"
          variant="outline"
          class="tabular-nums"
        >
          DSO {{ agingSummaries[0]!.dsoDays }} Tage
        </UBadge>
      </div>
      <div v-for="aging in agingSummaries" :key="aging.currency" class="space-y-2 text-sm">
        <p class="text-xs font-medium text-muted tabular-nums">
          {{ aging.currency }} · Offen {{ money(aging.openTotal, aging.currency) }} ({{ aging.openCount }})
          <template v-if="aging.overdueCount > 0">
            · Überfällig {{ money(aging.overdueTotal, aging.currency) }} ({{ aging.overdueCount }})
          </template>
          <template v-if="aging.dsoDays !== null"> · DSO {{ aging.dsoDays }} T.</template>
        </p>
        <div class="grid gap-2 sm:grid-cols-2 xl:grid-cols-5">
          <div
            v-for="bucket in aging.buckets"
            :key="bucket.key"
            class="rounded-xl border border-hairline bg-surface-muted/40 px-2.5 py-2 tabular-nums"
          >
            <p class="text-[0.7rem] text-muted">{{ bucket.label }}</p>
            <strong class="block text-xs font-semibold">{{ money(bucket.amount, aging.currency) }}</strong>
            <span class="text-[0.7rem] text-muted">{{ bucket.count }} Stk.</span>
          </div>
        </div>
      </div>
    </UCard>
    <UCard
      v-if="unbilledBacklog.length"
      :class="[portalCardClass({ accent: 'lilac' }), 'rounded-2xl']"
      :ui="{ body: 'space-y-3 p-4' }"
    >
      <h3 class="font-display text-sm font-semibold tracking-tight">
        Noch nicht abgerechnete Honorare (Backlog)
      </h3>
      <div v-for="backlog in unbilledBacklog" :key="backlog.currency" class="grid gap-2 sm:grid-cols-3">
        <FinanceKpi
          :label="`Abrechenbar · ${backlog.currency}`"
          :value="money(backlog.readyToBill, backlog.currency)"
          :hint="`${backlog.readyCount} Einsatz/Einsätze`"
          tone="mint"
        />
        <FinanceKpi
          :label="`In Prüfung · ${backlog.currency}`"
          :value="money(backlog.inReview, backlog.currency)"
          :hint="`${backlog.inReviewCount} Einsatz/Einsätze`"
          tone="yellow"
        />
        <FinanceKpi
          :label="`Erwartet · ${backlog.currency}`"
          :value="money(backlog.expected, backlog.currency)"
          :hint="`${backlog.expectedCount} Einsatz/Einsätze`"
          tone="blue"
        />
      </div>
    </UCard>
  </div>
</template>
