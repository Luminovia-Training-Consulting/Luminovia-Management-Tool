<script setup lang="ts">
import { computed } from 'vue'
import { parseCivilDate } from '../../../shared/courses/instants'
import type { Appointment } from '~/lib/agenda'
import type { Palette } from '~/lib/agenda-display'
import { getDateTimeFormatter } from '~/lib/format-cache'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AgendaList from '~/components/organisms/AgendaList.vue'
import AgendaMonth from '~/components/organisms/AgendaMonth.vue'
import AgendaWeek from '~/components/organisms/AgendaWeek.vue'

const props = defineProps<{
  status?: 'loading' | 'unavailable' | 'denied' | 'empty'
  hydrating?: boolean
  message?: string
  warning?: string
  warningCanRetry?: boolean
  monthly: boolean
  compact?: boolean
  hideList?: boolean
  canOpenOrders?: boolean
  day: string
  days: string[]
  weekDays?: string[]
  zone: string
  palette?: Palette
  monthRows: Map<string, Appointment[]>
  weekRows?: Map<string, Appointment[]>
  items: Appointment[]
  display: Appointment[]
  selected?: Appointment
}>()

const emit = defineEmits<{
  retry: []
  navigate: [day: string]
  select: [item: Appointment]
  open: [item: Appointment, day?: string]
}>()

const showGrid = computed(
  () => props.monthly || (!props.compact && Boolean(props.weekDays?.length && props.weekRows)),
)
const showProgressBar = computed(() => Boolean(props.hydrating || props.status === 'loading'))

function civilDayDiff(from: string, to: string): number | null {
  const start = parseCivilDate(from)
  const end = parseCivilDate(to)
  if (!start || !end) return null
  const startUtc = Date.UTC(start.year, start.month - 1, start.day)
  const endUtc = Date.UTC(end.year, end.month - 1, end.day)
  return Math.round((endUtc - startUtc) / 86_400_000)
}

const nextAppointment = computed<{ day: string; daysAhead: number; label: string } | null>(() => {
  if (props.hideList || props.status || props.warning || !props.items.length || props.display.length) {
    return null
  }
  const afterDay =
    !props.monthly && props.weekDays?.length ? props.weekDays[props.weekDays.length - 1]! : props.day
  const isoDay = getDateTimeFormatter('sv-SE', {
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    timeZone: props.zone,
  })
  let bestDay = ''
  let bestStart = ''
  let bestMs = Number.POSITIVE_INFINITY
  for (const item of props.items) {
    const startMs = Date.parse(item.start)
    if (!Number.isFinite(startMs)) continue
    const itemDay = isoDay.format(new Date(startMs))
    if (itemDay <= afterDay) continue
    if (!bestDay || itemDay < bestDay || (itemDay === bestDay && startMs < bestMs)) {
      bestDay = itemDay
      bestStart = item.start
      bestMs = startMs
    }
  }
  if (!bestDay) return null
  const daysAhead = civilDayDiff(props.day, bestDay)
  if (daysAhead === null || daysAhead < 1) return null
  const label = getDateTimeFormatter('de-DE', {
    day: '2-digit',
    month: '2-digit',
    timeZone: props.zone,
  }).format(new Date(bestStart))
  return { day: bestDay, daysAhead, label }
})

const emptyDayMessage = computed(() => {
  const base = props.monthly
    ? 'Keine passenden Termine an diesem Tag.'
    : 'Keine passenden Termine in dieser Woche.'
  if (!nextAppointment.value) return base
  const days = nextAppointment.value.daysAhead
  return `${base} ${days === 1 ? 'Nächster Termin in 1 Tag.' : `Nächster Termin in ${days} Tagen.`}`
})
</script>
<template>
  <UAlert
    v-if="warning"
    color="warning"
    variant="subtle"
    role="alert"
    icon="i-lucide-alert-triangle"
    orientation="horizontal"
    :title="warning"
  >
    <template v-if="warningCanRetry" #actions>
      <UButton color="neutral" variant="outline" size="sm" @click="emit('retry')"> Erneut versuchen </UButton>
    </template>
  </UAlert>
  <p v-if="status === 'loading' && items.length" role="status" class="text-sm text-muted">
    Weitere Termine werden geladen …
  </p>
  <AsyncState
    v-else-if="status && (status !== 'loading' || (!showGrid && !items.length))"
    :state="status"
    :icon="status === 'empty' ? 'i-lucide-calendar-days' : undefined"
    :title="status === 'empty' ? 'Keine Termine im gewählten Zeitraum' : undefined"
    :message="message"
    @retry="emit('retry')"
  >
    <template v-if="status === 'empty'" #actions>
      <UButton
        v-if="canOpenOrders"
        to="/orders"
        color="primary"
        variant="soft"
        size="sm"
        icon="i-lucide-briefcase"
        class="rounded-full"
        >Aufträge ansehen</UButton
      >
      <UButton
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-refresh-cw"
        class="rounded-full"
        @click="emit('retry')"
        >Aktualisieren</UButton
      >
    </template>
  </AsyncState>
  <div v-if="showGrid" class="relative min-w-0" :aria-busy="showProgressBar || undefined">
    <div
      v-if="showProgressBar"
      role="progressbar"
      aria-label="Termine werden geladen"
      class="pointer-events-none absolute inset-x-0 top-0 z-20 h-0.5 overflow-hidden rounded-t-2xl bg-calendar/20"
    >
      <div class="shimmer-bar h-full w-full bg-calendar/30" />
    </div>
    <AgendaMonth
      v-if="monthly"
      :day="day"
      :days="days"
      :palette="palette"
      :rows="monthRows"
      :selected="selected"
      @select="emit('navigate', $event)"
      @open="(item, cellDay) => emit('open', item, cellDay)"
    />
    <AgendaWeek
      v-else-if="!compact && weekDays?.length && weekRows"
      :days="weekDays"
      :rows="weekRows"
      :zone="zone"
      :palette="palette"
      @select="emit('open', $event)"
    />
  </div>
  <div
    v-else-if="showProgressBar && items.length"
    role="progressbar"
    aria-label="Termine werden geladen"
    class="relative h-0.5 overflow-hidden rounded-full bg-calendar/20"
  >
    <div class="shimmer-bar h-full w-full bg-calendar/30" />
  </div>
  <AgendaList
    v-if="!hideList && display.length"
    :compact="compact"
    :can-open-orders="canOpenOrders"
    :zone="zone"
    :items="display"
    :palette="palette"
    @select="emit('select', $event)"
  />
  <AsyncState
    v-else-if="!hideList && !status && !warning && items.length"
    state="empty"
    icon="i-lucide-calendar-days"
    :message="emptyDayMessage"
  >
    <template v-if="nextAppointment" #actions>
      <UButton
        color="primary"
        variant="soft"
        size="sm"
        icon="i-lucide-calendar-arrow-up"
        class="rounded-full"
        @click="emit('navigate', nextAppointment.day)"
        >Zum nächsten Termin ({{ nextAppointment.label }})</UButton
      >
    </template>
  </AsyncState>
</template>
