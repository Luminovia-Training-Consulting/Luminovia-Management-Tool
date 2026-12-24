<script setup lang="ts">
import { rateLabels, type AssignmentSnapshot, type AssignmentChange } from '~/lib/assignment-changes'
import { shortInstant } from '~/lib/review-command'
import { portalCardClass } from '~/lib/tones'
import { money } from '../../../shared/courses/dates'
defineProps<{
  label: string
  value: AssignmentSnapshot
  commercial: boolean
  price?: NonNullable<AssignmentChange['customer_price']>['original']
}>()
</script>
<template>
  <UCard
    :class="[portalCardClass({ accent: 'yellow' }), 'rounded-2xl wrap-anywhere']"
    :ui="{ body: 'grid content-start gap-3 p-5' }"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display font-semibold">{{ label }}</h3>
      <UBadge v-if="value.cancel" color="error" variant="subtle">Stornierung</UBadge>
    </div>
    <div v-if="value.scope">
      <h4 class="text-sm text-muted-foreground">Leistungsumfang</h4>
      <p class="whitespace-pre-wrap">{{ value.scope }}</p>
    </div>
    <div>
      <h4 class="text-sm text-muted-foreground">
        {{ value.delivery_type === 'online' ? 'Online' : 'Vor Ort' }}
      </h4>
      <p>{{ value.location_hidden ? 'Ort noch nicht freigegeben' : value.location || 'Noch offen' }}</p>
    </div>
    <div>
      <h4 class="text-sm text-muted-foreground">Termine · {{ value.time_zone }}</h4>
      <ol class="divide-y divide-hairline/80">
        <li v-for="(slot, index) in value.sessions" :key="index" class="py-2 text-sm tabular-nums">
          {{ shortInstant(slot.starts_at, value.time_zone) }} –
          {{ shortInstant(slot.ends_at, value.time_zone) }}
        </li>
      </ol>
    </div>
    <div v-if="commercial && value.terms">
      <h4 class="text-sm text-muted-foreground">Konditionen</h4>
      <p class="whitespace-pre-wrap">{{ value.terms }}</p>
    </div>
    <div v-if="commercial && value.total_amount !== null && value.currency">
      <h4 class="text-sm text-muted-foreground">Honorar gesamt</h4>
      <strong class="tabular-nums">{{ money(value.total_amount, value.currency, 'de') }}</strong>
      <p v-if="value.rate_unit && value.amount !== null && value.rate_unit !== 'fixed_total'" class="text-sm">
        {{ rateLabels[value.rate_unit] }} · {{ money(value.amount, value.currency, 'de') }}
      </p>
    </div>
    <div v-if="price">
      <h4 class="text-sm text-muted-foreground">Kundenpreis gesamt</h4>
      <strong>{{ money(price.total_amount, price.currency, 'de') }}</strong>
      <p v-if="price.rate_unit !== 'fixed_total'" class="text-sm">
        {{ rateLabels[price.rate_unit] }} · {{ money(price.amount, price.currency, 'de') }}
      </p>
    </div>
  </UCard>
</template>
