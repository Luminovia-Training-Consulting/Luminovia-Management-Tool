<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { calendarFile } from '../../../shared/calendar/ical'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { saveBlob } from '~/lib/document-download'
import { money } from '~/lib/finance'
import { featureAccent } from '~/lib/feature-accents'
import { jobCustomer, jobMode, jobTime, jobTotal, type JobDetail } from '~/lib/jobs'
import type { Allocation } from '~/lib/orders'
import { portalCardClass } from '~/lib/tones'
import { cn } from '~/lib/utils'

export interface OfferDeliverySummary {
  mode?: string | null
  locations?: Array<{ city?: string | null; country?: string | null }>
}

const props = defineProps<{
  job: JobDetail
  allocation?: Allocation
  verified: boolean
  delivery?: OfferDeliverySummary | null
  deliveryLoading?: boolean
  deliveryError?: boolean
}>()
const emit = defineEmits<{
  loadDelivery: []
}>()

const deliveryOpen = ref(false)
const copied = ref(false)
let copyTimer: ReturnType<typeof setTimeout> | undefined
onBeforeUnmount(() => clearTimeout(copyTimer))
watch(
  () => props.job.id,
  () => {
    deliveryOpen.value = false
    copied.value = false
  },
)
function onDeliveryToggle(open: boolean) {
  deliveryOpen.value = open
  if (open && props.delivery === undefined && !props.deliveryLoading) {
    emit('loadDelivery')
  }
}

const modeLabels: Record<string, string> = {
  online: 'Online',
  onsite: 'Vor Ort',
  hybrid: 'Hybrid',
  mixed: 'Gemischt',
}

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
function exportJobIcs() {
  const events = slots.value
    .filter((slot) => Date.parse(slot.ends_at) > Date.parse(slot.starts_at))
    .map((slot) => ({
      id: slot.id,
      kind: 'assignment' as const,
      title: props.job.title || 'Auftrag',
      starts_at: slot.starts_at,
      ends_at: slot.ends_at,
      time_zone: props.job.time_zone || 'UTC',
    }))
  if (!events.length) return
  const ics = calendarFile(events, props.job.title || 'Auftrag')
  saveBlob(new Blob([ics], { type: 'text/calendar;charset=utf-8' }), 'auftrag.ics')
}
async function copySummary() {
  const lines = [
    props.job.title,
    jobCustomer(props.job) ? `Auftraggeber: ${jobCustomer(props.job)}` : '',
    `Durchführung: ${[jobMode(props.job), !props.job.dispatch_only && props.job.location].filter(Boolean).join(' · ')}`,
    props.verified && fee.value ? `Honorar: ${fee.value}${rate.value ? ` (${rate.value})` : ''}` : '',
    span.value ? `Zeitraum: ${span.value} (${props.job.time_zone})` : '',
    ...slots.value.map((slot) => `- ${jobTime(props.job.time_zone, slot.starts_at, slot.ends_at)}`),
  ].filter(Boolean)
  try {
    await navigator.clipboard.writeText(lines.join('\n'))
    copied.value = true
    clearTimeout(copyTimer)
    copyTimer = setTimeout(() => (copied.value = false), 2000)
  } catch {
    copied.value = false
  }
}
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
    <UCard :class="[portalCardClass({ accent: 'mint' }), 'rounded-2xl']" :ui="{ body: 'grid gap-4' }">
      <header class="flex flex-wrap items-center justify-between gap-2">
        <h3 :class="sectionTitle">
          <span :class="cn(iconChip, facts.chip)">
            <UIcon name="i-lucide-building-2" class="size-4" aria-hidden="true" />
          </span>
          Eckdaten
        </h3>
        <div class="flex flex-wrap items-center gap-1.5">
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            :icon="copied ? 'i-lucide-check' : 'i-lucide-copy'"
            class="rounded-full"
            @click="copySummary"
          >
            {{ copied ? 'Kopiert' : 'Zusammenfassung kopieren' }}
          </UButton>
          <UButton
            v-if="verified && slots.length"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-download"
            class="rounded-full"
            @click="exportJobIcs"
          >
            .ics exportieren
          </UButton>
        </div>
      </header>
      <dl class="grid min-w-0 gap-4 sm:grid-cols-2">
        <div v-if="jobCustomer(job)" class="grid min-w-0 gap-1">
          <dt :class="label">Auftraggeber</dt>
          <dd class="font-medium wrap-anywhere">{{ jobCustomer(job) }}</dd>
        </div>
        <div class="grid min-w-0 gap-1">
          <dt :class="label">Durchführung</dt>
          <dd class="flex min-w-0 flex-wrap items-center gap-2 font-medium wrap-anywhere">
            <UIcon
              v-if="job.delivery_type === 'online'"
              name="i-lucide-monitor"
              :class="cn('size-4 shrink-0', facts.ink)"
              aria-hidden="true"
            />
            <UIcon
              v-else
              name="i-lucide-map-pin"
              :class="cn('size-4 shrink-0', facts.ink)"
              aria-hidden="true"
            />
            <span>{{ [jobMode(job), !job.dispatch_only && job.location].filter(Boolean).join(' · ') }}</span>
          </dd>
        </div>
        <div
          v-if="!allocation && !job.dispatch_only && job.status === 'published'"
          class="grid min-w-0 gap-1"
        >
          <dt :class="label">Freie Plätze</dt>
          <dd class="flex min-w-0 flex-wrap items-center gap-2 font-medium tabular-nums">
            <UIcon name="i-lucide-users" :class="cn('size-4 shrink-0', facts.ink)" aria-hidden="true" />
            <span>{{ job.open_positions }} von {{ job.capacity }}</span>
          </dd>
        </div>
        <div v-if="!allocation && !job.dispatch_only && job.claim_deadline" class="grid min-w-0 gap-1">
          <dt :class="label">Annahmefrist</dt>
          <dd class="flex min-w-0 flex-wrap items-center gap-2 font-medium tabular-nums">
            <UIcon name="i-lucide-clock" :class="cn('size-4 shrink-0', facts.ink)" aria-hidden="true" />
            <span>{{ jobTime(job.time_zone, job.claim_deadline) }}</span>
          </dd>
        </div>
      </dl>
      <PortalDisclosure
        :open="deliveryOpen"
        label="Durchführung & Orte"
        class="rounded-xl text-sm"
        content-class="grid gap-2 pt-2"
        @toggle="onDeliveryToggle"
      >
        <p v-if="deliveryLoading" class="text-muted-foreground" role="status">
          Durchführungsdetails werden geladen …
        </p>
        <p v-else-if="deliveryError" class="text-danger">
          Durchführungsdetails konnten nicht geladen werden.
        </p>
        <template v-else-if="delivery">
          <p v-if="delivery.mode" class="font-medium">
            Modus: {{ modeLabels[delivery.mode] ?? delivery.mode }}
          </p>
          <ul v-if="delivery.locations?.length" class="grid min-w-0 gap-1 text-muted-foreground">
            <li
              v-for="(loc, idx) in delivery.locations"
              :key="idx"
              class="flex min-w-0 items-start gap-2 wrap-anywhere"
            >
              <UIcon name="i-lucide-map-pin" class="mt-0.5 size-3.5 shrink-0" aria-hidden="true" />
              <span>{{ [loc.city, loc.country].filter(Boolean).join(', ') || 'Ort offen' }}</span>
            </li>
          </ul>
          <p v-else class="text-muted-foreground">Keine zusätzlichen Durchführungsorte hinterlegt.</p>
        </template>
        <p v-else class="text-muted-foreground">Keine Durchführungsdetails verfügbar.</p>
      </PortalDisclosure>
    </UCard>

    <UCard
      v-if="(verified && fee) || showTerms"
      :class="[portalCardClass({ accent: 'peach' }), 'rounded-2xl']"
      :ui="{ body: 'grid gap-4' }"
    >
      <h3 :class="sectionTitle">
        <span :class="cn(iconChip, conditions.chip)">
          <UIcon name="i-lucide-receipt" class="size-4" aria-hidden="true" />
        </span>
        Konditionen
      </h3>
      <dl v-if="verified && fee" class="grid gap-1">
        <dt :class="label">Gesamthonorar</dt>
        <dd class="font-display text-3xl font-bold tracking-tight tabular-nums">{{ fee }}</dd>
        <dd v-if="rate" class="text-xs text-muted-foreground tabular-nums">{{ rate }}</dd>
      </dl>
      <section v-if="showTerms" class="grid gap-2 border-t border-hairline/80 pt-4">
        <h4 class="font-semibold">Bedingungen</h4>
        <UBadge
          v-if="!allocation && job.requires_contract"
          color="warning"
          variant="soft"
          class="justify-self-start"
        >
          Vertrag erforderlich
        </UBadge>
        <p class="leading-relaxed whitespace-pre-line">{{ terms }}</p>
      </section>
    </UCard>

    <UCard
      v-if="job.dispatch_only || job.description"
      :class="[portalCardClass({ accent: 'lilac' }), 'rounded-2xl']"
      :ui="{ body: 'grid gap-3' }"
    >
      <h3 :class="sectionTitle">
        <span :class="cn(iconChip, about.chip)">
          <UIcon name="i-lucide-file-text" class="size-4" aria-hidden="true" />
        </span>
        Beschreibung
      </h3>
      <p v-if="job.dispatch_only" class="text-muted-foreground">
        Für diesen Auftrag sind nur Dispositionsdaten freigegeben.
      </p>
      <p v-else class="leading-relaxed whitespace-pre-line">{{ job.description }}</p>
    </UCard>

    <UCard
      v-if="verified"
      :class="[portalCardClass({ accent: 'yellow' }), 'rounded-2xl']"
      :ui="{ body: 'grid gap-3' }"
    >
      <header class="flex flex-wrap items-center justify-between gap-2">
        <h3 :class="sectionTitle">
          <span :class="cn(iconChip, dates.chip)">
            <UIcon name="i-lucide-calendar-days" class="size-4" aria-hidden="true" />
          </span>
          Termine
        </h3>
        <UBadge v-if="slots.length" color="neutral" variant="outline" class="tabular-nums">
          {{ slots.length }} {{ slots.length === 1 ? 'Termin' : 'Termine' }}
        </UBadge>
      </header>
      <div
        v-if="span"
        class="grid gap-0.5 rounded-r-xl border-l-2 border-l-tone bg-surface-muted/40 py-2 pr-3 pl-3"
      >
        <p :class="label">Durchführungszeitraum</p>
        <p class="font-medium tabular-nums">{{ span }}</p>
      </div>
      <p class="text-xs text-muted-foreground">Zeitzone: {{ job.time_zone }}</p>
      <ul
        v-if="slots.length"
        class="max-h-96 divide-y divide-hairline/80 overflow-y-auto rounded-xl border border-hairline/80 bg-surface-muted/30 tabular-nums"
      >
        <li
          v-for="slot in slots"
          :key="slot.id"
          class="flex min-w-0 items-start gap-3 px-4 py-2.5 font-medium"
        >
          <UIcon
            name="i-lucide-calendar-days"
            :class="cn('mt-0.5 size-4 shrink-0', dates.ink)"
            aria-hidden="true"
          />
          <span class="min-w-0 wrap-anywhere">{{
            jobTime(job.time_zone, slot.starts_at, slot.ends_at)
          }}</span>
        </li>
      </ul>
      <p v-else class="text-muted-foreground">Noch keine Termine geplant.</p>
    </UCard>
  </div>
</template>
