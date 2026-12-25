<script setup lang="ts">
import type { DashboardFinancialSummaryRow } from '~/lib/dashboard'
import { formatCurrencyDe } from '~/lib/format-cache'
import { portalCardClass } from '~/lib/tones'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'

const open = defineModel<boolean>('open', { required: true })

defineProps<{
  companyScope: boolean
  rows: DashboardFinancialSummaryRow[] | undefined
  state: 'idle' | 'loading' | 'unavailable' | 'denied'
}>()

const emit = defineEmits<{
  retry: []
}>()

const financeKindLabels: Record<DashboardFinancialSummaryRow['kind'], string> = {
  platform: 'Plattform',
  client: 'Unternehmen',
  lecturer: 'Dozenten',
}
</script>

<template>
  <UCard :class="portalCardClass({ accent: 'mint', surface: 'tile' })" :ui="{ body: 'p-4' }">
    <PortalDisclosure
      v-model:open="open"
      :label="companyScope ? 'Finanzüberblick (Unternehmen)' : 'Finanzüberblick'"
    >
      <template #icon
        ><UIcon name="i-lucide-wallet" aria-hidden="true" class="size-4 shrink-0 text-tone"
      /></template>
      <AsyncState
        v-if="state === 'loading' || state === 'denied' || state === 'unavailable'"
        :state="state"
        :variant="state === 'loading' ? 'grid' : undefined"
        @retry="emit('retry')"
      />
      <AsyncState v-else-if="rows && !rows.length" state="empty" message="Keine Finanzdaten vorhanden." />
      <dl v-else-if="rows?.length" class="mt-2 grid gap-2 text-sm sm:grid-cols-2 lg:grid-cols-3">
        <div
          v-for="(row, index) in rows"
          :key="`${row.kind}-${row.currency}-${row.organisation_id ?? index}`"
          class="grid gap-0.5 rounded-xl border border-hairline/80 bg-surface-muted/40 px-3.5 py-2.5"
        >
          <dt class="truncate text-xs text-muted">
            {{ row.organisation_name || financeKindLabels[row.kind] }} · {{ row.currency }}
          </dt>
          <dd class="font-display text-lg font-semibold tabular-nums">
            {{ formatCurrencyDe(row.amount, row.currency) }}
          </dd>
          <dd v-if="row.accepted_gross !== null" class="text-xs text-muted tabular-nums">
            Akzeptiert brutto: {{ formatCurrencyDe(row.accepted_gross, row.currency) }}
          </dd>
        </div>
      </dl>
    </PortalDisclosure>
  </UCard>
</template>
