<script setup lang="ts">
import { CalendarDays, Clock, FileText, MapPin, Monitor, Receipt, Users, Building2 } from 'lucide-vue-next'
import { computed } from 'vue'
import Card from '~/components/ui/Card.vue'
import type { Allocation } from '~/lib/orders'
import { money } from '~/lib/finance'
import { accentCardClass, featureAccent } from '~/lib/feature-accents'
import { jobCustomer, jobMode, jobTime, jobTotal, type JobDetail } from '~/lib/jobs'
import { cn } from '~/lib/utils'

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
const span = computed(() => {
  const first = slots.value[0]
  const last = slots.value.at(-1)
  if (!first || !last) return ''
  return `${jobTime(props.job.time_zone, first.starts_at)} – ${jobTime(props.job.time_zone, last.ends_at)}`
})
const terms = computed(() => (props.allocation ? props.allocation.terms : props.job.terms))
const showTerms = computed(
  () =>
    props.verified &&
    !props.job.dispatch_only &&
    !!(terms.value || (!props.allocation && props.job.requires_contract)),
)
const facts = featureAccent('mint')
const conditions = featureAccent('peach')
const about = featureAccent('lilac')
const dates = featureAccent('yellow')
const sectionTitle = 'flex items-center gap-2.5 font-display text-lg font-bold tracking-tight'
const iconChip = 'grid size-8 shrink-0 place-items-center rounded-xl'
const label = 'text-[0.7rem] font-semibold tracking-[0.12em] text-muted-foreground uppercase'
</script>

<template>
  <div class="grid min-w-0 gap-5 text-sm wrap-anywhere">
    <Card :class="cn('grid gap-4 rounded-2xl', accentCardClass(facts))">
      <h3 :class="sectionTitle">
        <span :class="cn(iconChip, facts.chip)"><Building2 class="size-4" aria-hidden="true" /></span>
        Eckdaten
      </h3>
      <dl class="grid gap-4 sm:grid-cols-2">
        <div v-if="jobCustomer(job)" class="grid gap-1">
          <dt :class="label">Auftraggeber</dt>
          <dd class="font-medium">{{ jobCustomer(job) }}</dd>
        </div>
        <div class="grid gap-1">
          <dt :class="label">Durchführung</dt>
          <dd class="inline-flex items-center gap-2 font-medium">
            <Monitor
              v-if="job.delivery_type === 'online'"
              :class="cn('size-4', facts.ink)"
              aria-hidden="true"
            />
            <MapPin v-else :class="cn('size-4', facts.ink)" aria-hidden="true" />
            {{ [jobMode(job), !job.dispatch_only && job.location].filter(Boolean).join(' · ') }}
          </dd>
        </div>
        <div v-if="!allocation && !job.dispatch_only && job.status === 'published'" class="grid gap-1">
          <dt :class="label">Freie Plätze</dt>
          <dd class="inline-flex items-center gap-2 font-medium">
            <Users :class="cn('size-4', facts.ink)" aria-hidden="true" />
            {{ job.open_positions }} von {{ job.capacity }}
          </dd>
        </div>
        <div v-if="!allocation && !job.dispatch_only && job.claim_deadline" class="grid gap-1">
          <dt :class="label">Annahmefrist</dt>
          <dd class="inline-flex items-center gap-2 font-medium">
            <Clock :class="cn('size-4', facts.ink)" aria-hidden="true" />
            {{ jobTime(job.time_zone, job.claim_deadline) }}
          </dd>
        </div>
      </dl>
    </Card>

    <Card
      v-if="(verified && fee) || showTerms"
      :class="cn('grid gap-4 rounded-2xl', accentCardClass(conditions))"
    >
      <h3 :class="sectionTitle">
        <span :class="cn(iconChip, conditions.chip)"><Receipt class="size-4" aria-hidden="true" /></span>
        Konditionen
      </h3>
      <dl v-if="verified && fee" class="grid gap-1">
        <dt :class="label">Gesamthonorar</dt>
        <dd class="font-display text-3xl font-bold tracking-tight tabular-nums">{{ fee }}</dd>
        <dd v-if="rate" class="text-xs text-muted-foreground tabular-nums">{{ rate }}</dd>
      </dl>
      <section v-if="showTerms" class="grid gap-2 border-t border-hairline pt-4">
        <h4 class="font-semibold">Bedingungen</h4>
        <p
          v-if="!allocation && job.requires_contract"
          class="justify-self-start rounded-full bg-warning/10 px-3 py-1 text-xs font-semibold text-warning ring-1 ring-warning/25 ring-inset"
        >
          Vertrag erforderlich
        </p>
        <p class="leading-relaxed whitespace-pre-line">{{ terms }}</p>
      </section>
    </Card>

    <Card
      v-if="job.dispatch_only || job.description"
      :class="cn('grid gap-3 rounded-2xl', accentCardClass(about))"
    >
      <h3 :class="sectionTitle">
        <span :class="cn(iconChip, about.chip)"><FileText class="size-4" aria-hidden="true" /></span>
        Beschreibung
      </h3>
      <p v-if="job.dispatch_only" class="text-muted-foreground">
        Für diesen Auftrag sind nur Dispositionsdaten freigegeben.
      </p>
      <p v-else class="leading-relaxed whitespace-pre-line">{{ job.description }}</p>
    </Card>

    <Card v-if="verified" :class="cn('grid gap-3 rounded-2xl', accentCardClass(dates))">
      <header class="flex flex-wrap items-center justify-between gap-2">
        <h3 :class="sectionTitle">
          <span :class="cn(iconChip, dates.chip)"><CalendarDays class="size-4" aria-hidden="true" /></span>
          Termine
        </h3>
        <span
          v-if="slots.length"
          class="rounded-full border border-hairline px-3 py-1 text-xs text-muted-foreground"
          >{{ slots.length }} {{ slots.length === 1 ? 'Termin' : 'Termine' }}</span
        >
      </header>
      <div
        v-if="span"
        class="grid gap-0.5 rounded-r-xl border-l-2 border-l-calendar-yellow bg-surface-muted/40 py-2 pl-3 pr-3"
      >
        <p :class="label">Durchführungszeitraum</p>
        <p class="font-medium tabular-nums">{{ span }}</p>
      </div>
      <p class="text-xs text-muted-foreground">Zeitzone: {{ job.time_zone }}</p>
      <ul
        v-if="slots.length"
        class="max-h-96 divide-y divide-hairline overflow-y-auto rounded-xl border border-hairline bg-surface-muted/30 tabular-nums"
      >
        <li v-for="slot in slots" :key="slot.id" class="flex items-center gap-3 px-4 py-2.5 font-medium">
          <CalendarDays :class="cn('size-4 shrink-0', dates.ink)" aria-hidden="true" />
          {{ jobTime(job.time_zone, slot.starts_at, slot.ends_at) }}
        </li>
      </ul>
      <p v-else>Noch keine Termine geplant.</p>
    </Card>
  </div>
</template>
