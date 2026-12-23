<script setup lang="ts">
import { money } from '~/lib/finance'
import { getNumberFormatter } from '~/lib/format-cache'
import { kinds } from '~/lib/compensation'
import type { CompensationProjection } from '../../../shared/courses/training-commercial-types'
import Badge from '~/components/ui/Badge.vue'
defineProps<{ value: CompensationProjection; label: string }>()
const units = getNumberFormatter('de-DE', { maximumFractionDigits: 4 })
</script>
<template>
  <section class="grid min-w-0 gap-3 rounded-lg bg-muted/50 p-3 text-sm">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h4 class="font-semibold">{{ label }}</h4>
      <Badge variant="outline">{{ value.paid_teaching_minutes }} bezahlte Minuten</Badge>
    </div>
    <p class="text-xs text-muted-foreground">
      {{ value.teaching_days }} Unterrichtstage · {{ value.physical_days }} vor Ort
    </p>
    <dl class="grid gap-2">
      <div class="grid gap-1 border-b pb-2">
        <dt>Grundpreis</dt>
        <dd class="text-xs text-muted-foreground">
          Unternehmen {{ money(value.base_customer, value.currency) }} · Lehrkraft
          {{ money(value.base_lecturer, value.currency) }}
        </dd>
      </div>
      <div v-for="(line, i) in value.components" :key="i" class="grid gap-1 border-b pb-2">
        <dt class="wrap-anywhere">{{ line.label || kinds[line.kind] }} · {{ units.format(line.units) }}</dt>
        <dd class="text-xs text-muted-foreground">
          Unternehmen {{ money(line.customer_amount, value.currency) }} · Lehrkraft
          {{ money(line.lecturer_amount, value.currency) }} · Plattform
          {{ money(line.platform_amount, value.currency) }}
        </dd>
      </div>
      <div
        v-for="total in [
          { label: 'Unternehmen', amount: value.customer_total },
          { label: 'Lehrkraft', amount: value.lecturer_total },
          { label: 'Plattform', amount: value.platform_total },
        ]"
        :key="total.label"
        class="flex flex-wrap justify-between gap-2 font-semibold"
      >
        <dt>{{ total.label }}</dt>
        <dd class="font-mono">{{ money(total.amount, value.currency) }}</dd>
      </div>
    </dl>
  </section>
</template>
