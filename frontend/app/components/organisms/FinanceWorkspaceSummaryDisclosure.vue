<script setup lang="ts">
import FinanceKpi from '~/components/atoms/FinanceKpi.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { money, type FinanceError, type FinanceInvoice } from '~/lib/finance'

export interface FinanceSummaryKpiRow {
  kind: 'platform' | 'client' | 'lecturer'
  currency: FinanceInvoice['currency']
  amount: number
  accepted_gross: number | null
  organisation_id: string | null
  organisation_name: string | null
}

defineProps<{
  loading: boolean
  loaded: boolean
  error?: FinanceError
  rows: FinanceSummaryKpiRow[]
}>()

const emit = defineEmits<{
  toggle: [open: boolean]
  retry: []
}>()
</script>

<template>
  <PortalDisclosure
    label="Finanzkennzahlen auf einen Blick"
    trigger-class="text-sm font-semibold"
    content-class="grid gap-3 pt-3"
    @toggle="emit('toggle', $event)"
  >
    <AsyncState v-if="loading" state="loading" variant="grid" :count="3" />
    <AsyncState v-else-if="error" :state="error" @retry="emit('retry')" />
    <AsyncState
      v-else-if="loaded && !rows.length"
      state="empty"
      message="Keine Finanzkennzahlen verfügbar."
    />
    <div v-else-if="rows.length" class="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
      <FinanceKpi
        v-for="(row, index) in rows"
        :key="row.kind + '-' + (row.organisation_id ?? 'all') + '-' + row.currency + '-' + index"
        :tone="row.kind === 'platform' ? 'lilac' : row.kind === 'client' ? 'blue' : 'mint'"
        :label="
          row.kind === 'platform'
            ? `Plattformmarge · ${row.currency}`
            : row.kind === 'client'
              ? `${row.organisation_name || 'Unternehmen'} · ${row.currency}`
              : `Honorarsumme · ${row.currency}`
        "
        :value="money(row.amount, row.currency)"
        :hint="
          row.accepted_gross !== null
            ? `Bestätigter Umsatz: ${money(row.accepted_gross, row.currency)}`
            : undefined
        "
      />
    </div>
  </PortalDisclosure>
</template>
