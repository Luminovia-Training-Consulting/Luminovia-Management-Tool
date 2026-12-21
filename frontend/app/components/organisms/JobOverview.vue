<script setup lang="ts">
import { computed } from 'vue'
import type { Allocation } from '~/lib/orders'
import { money } from '~/lib/finance'
import { jobCustomer, jobMode, jobTime, jobTotal, type JobDetail } from '~/lib/jobs'

const props = defineProps<{ job: JobDetail; allocation?: Allocation; verified: boolean }>()
const fee = computed(() =>
  props.allocation
    ? props.allocation.currency && props.allocation.total_amount !== undefined
      ? money(props.allocation.total_amount, props.allocation.currency)
      : null
    : jobTotal(props.job),
)
const rateUnits: Record<string, string> = {
  per_day: 'Tag',
  per_hour: 'Stunde',
  per_teaching_unit: 'Unterrichtseinheit',
}
const rate = computed(() => {
  const quote = props.allocation ?? props.job
  if (
    !props.verified ||
    !fee.value ||
    !quote.currency ||
    quote.amount == null ||
    !quote.rate_unit ||
    !rateUnits[quote.rate_unit]
  )
    return null
  return money(quote.amount, quote.currency) + ' / ' + rateUnits[quote.rate_unit]
})
const slots = computed(() => props.allocation?.assignment_sessions ?? props.job.job_sessions)
const terms = computed(() => (props.allocation ? props.allocation.terms : props.job.terms))
</script>

<template>
  <div class="space-y-5 text-sm wrap-anywhere">
    <dl class="grid gap-3">
      <div v-if="jobCustomer(job)">
        <dt class="text-xs text-muted-foreground">Auftraggeber</dt>
        <dd>{{ jobCustomer(job) }}</dd>
      </div>
      <div>
        <dt class="text-xs text-muted-foreground">Durchführung</dt>
        <dd>{{ [jobMode(job), !job.dispatch_only && job.location].filter(Boolean).join(' · ') }}</dd>
      </div>
      <div v-if="verified && fee">
        <dt class="text-xs text-muted-foreground">Gesamthonorar</dt>
        <dd class="font-semibold tabular-nums">{{ fee }}</dd>
        <dd v-if="rate" class="text-xs tabular-nums">{{ rate }}</dd>
      </div>
      <div v-if="!allocation && !job.dispatch_only && job.status === 'published'">
        <dt class="text-xs text-muted-foreground">Freie Plätze</dt>
        <dd>{{ job.open_positions }} von {{ job.capacity }}</dd>
      </div>
      <div v-if="!allocation && !job.dispatch_only && job.claim_deadline">
        <dt class="text-xs text-muted-foreground">Annahmefrist</dt>
        <dd>{{ jobTime(job.time_zone, job.claim_deadline) }}</dd>
      </div>
    </dl>
    <p v-if="job.dispatch_only" class="text-muted-foreground">
      Für diesen Auftrag sind nur Dispositionsdaten freigegeben.
    </p>
    <p v-else-if="job.description" class="whitespace-pre-line">{{ job.description }}</p>
    <section v-if="verified" class="space-y-2 border-t border-hairline pt-4">
      <h3 class="font-semibold">Termine</h3>
      <p class="text-xs text-muted-foreground">Zeitzone {{ job.time_zone }}</p>
      <ul v-if="slots.length" class="space-y-2 tabular-nums">
        <li v-for="slot in slots" :key="slot.id">
          {{ jobTime(job.time_zone, slot.starts_at, slot.ends_at) }}
        </li>
      </ul>
      <p v-else>Noch keine Termine geplant.</p>
    </section>
    <section
      v-if="verified && !job.dispatch_only && (terms || (!allocation && job.requires_contract))"
      class="space-y-2 border-t border-hairline pt-4"
    >
      <h3 class="font-semibold">Bedingungen</h3>
      <p v-if="!allocation && job.requires_contract">Vertrag erforderlich</p>
      <p class="whitespace-pre-line">{{ terms }}</p>
    </section>
  </div>
</template>
