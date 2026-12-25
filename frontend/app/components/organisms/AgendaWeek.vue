<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { getISODay } from 'date-fns'
import { parseCivilDate, validZone } from '../../../shared/courses/instants'
import { dayKey, type Appointment } from '~/lib/agenda'
import { tone, tones, type Palette } from '~/lib/agenda-display'
import { getDateTimeFormatter } from '~/lib/format-cache'

const DEFAULT_START_HOUR = 7
const DEFAULT_END_HOUR = 21
const SLOT_MINUTES = 15
const SLOTS_PER_HOUR = 60 / SLOT_MINUTES
const MAX_SLOTS = 24 * SLOTS_PER_HOUR

// Static literal class tokens so Tailwind v4 compiles every grid track without inline :style attributes.
const ROW_STARTS = [
  'row-start-1',
  'row-start-2',
  'row-start-3',
  'row-start-4',
  'row-start-5',
  'row-start-6',
  'row-start-7',
  'row-start-8',
  'row-start-9',
  'row-start-10',
  'row-start-11',
  'row-start-12',
  'row-start-13',
  'row-start-14',
  'row-start-15',
  'row-start-16',
  'row-start-17',
  'row-start-18',
  'row-start-19',
  'row-start-20',
  'row-start-21',
  'row-start-22',
  'row-start-23',
  'row-start-24',
  'row-start-25',
  'row-start-26',
  'row-start-27',
  'row-start-28',
  'row-start-29',
  'row-start-30',
  'row-start-31',
  'row-start-32',
  'row-start-33',
  'row-start-34',
  'row-start-35',
  'row-start-36',
  'row-start-37',
  'row-start-38',
  'row-start-39',
  'row-start-40',
  'row-start-41',
  'row-start-42',
  'row-start-43',
  'row-start-44',
  'row-start-45',
  'row-start-46',
  'row-start-47',
  'row-start-48',
  'row-start-49',
  'row-start-50',
  'row-start-51',
  'row-start-52',
  'row-start-53',
  'row-start-54',
  'row-start-55',
  'row-start-56',
  'row-start-57',
  'row-start-58',
  'row-start-59',
  'row-start-60',
  'row-start-61',
  'row-start-62',
  'row-start-63',
  'row-start-64',
  'row-start-65',
  'row-start-66',
  'row-start-67',
  'row-start-68',
  'row-start-69',
  'row-start-70',
  'row-start-71',
  'row-start-72',
  'row-start-73',
  'row-start-74',
  'row-start-75',
  'row-start-76',
  'row-start-77',
  'row-start-78',
  'row-start-79',
  'row-start-80',
  'row-start-81',
  'row-start-82',
  'row-start-83',
  'row-start-84',
  'row-start-85',
  'row-start-86',
  'row-start-87',
  'row-start-88',
  'row-start-89',
  'row-start-90',
  'row-start-91',
  'row-start-92',
  'row-start-93',
  'row-start-94',
  'row-start-95',
  'row-start-96',
] as const

const ROW_SPANS = [
  'row-span-1',
  'row-span-2',
  'row-span-3',
  'row-span-4',
  'row-span-5',
  'row-span-6',
  'row-span-7',
  'row-span-8',
  'row-span-9',
  'row-span-10',
  'row-span-11',
  'row-span-12',
  'row-span-13',
  'row-span-14',
  'row-span-15',
  'row-span-16',
  'row-span-17',
  'row-span-18',
  'row-span-19',
  'row-span-20',
  'row-span-21',
  'row-span-22',
  'row-span-23',
  'row-span-24',
  'row-span-25',
  'row-span-26',
  'row-span-27',
  'row-span-28',
  'row-span-29',
  'row-span-30',
  'row-span-31',
  'row-span-32',
  'row-span-33',
  'row-span-34',
  'row-span-35',
  'row-span-36',
  'row-span-37',
  'row-span-38',
  'row-span-39',
  'row-span-40',
  'row-span-41',
  'row-span-42',
  'row-span-43',
  'row-span-44',
  'row-span-45',
  'row-span-46',
  'row-span-47',
  'row-span-48',
  'row-span-49',
  'row-span-50',
  'row-span-51',
  'row-span-52',
  'row-span-53',
  'row-span-54',
  'row-span-55',
  'row-span-56',
  'row-span-57',
  'row-span-58',
  'row-span-59',
  'row-span-60',
  'row-span-61',
  'row-span-62',
  'row-span-63',
  'row-span-64',
  'row-span-65',
  'row-span-66',
  'row-span-67',
  'row-span-68',
  'row-span-69',
  'row-span-70',
  'row-span-71',
  'row-span-72',
  'row-span-73',
  'row-span-74',
  'row-span-75',
  'row-span-76',
  'row-span-77',
  'row-span-78',
  'row-span-79',
  'row-span-80',
  'row-span-81',
  'row-span-82',
  'row-span-83',
  'row-span-84',
  'row-span-85',
  'row-span-86',
  'row-span-87',
  'row-span-88',
  'row-span-89',
  'row-span-90',
  'row-span-91',
  'row-span-92',
  'row-span-93',
  'row-span-94',
  'row-span-95',
  'row-span-96',
] as const

const CLUSTER_COLS = [
  'grid-cols-1',
  'grid-cols-1',
  'grid-cols-2',
  'grid-cols-3',
  'grid-cols-4',
  'grid-cols-5',
  'grid-cols-6',
] as const

const COL_STARTS = [
  'col-start-1',
  'col-start-2',
  'col-start-3',
  'col-start-4',
  'col-start-5',
  'col-start-6',
] as const

function rowStartClass(zeroBasedSlot: number): string {
  return ROW_STARTS[Math.max(0, Math.min(ROW_STARTS.length - 1, zeroBasedSlot))]!
}

function rowSpanClass(slotCount: number): string {
  return ROW_SPANS[Math.max(0, Math.min(ROW_SPANS.length - 1, slotCount - 1))]!
}

function clusterColsClass(lanes: number): string {
  return CLUSTER_COLS[Math.max(1, Math.min(CLUSTER_COLS.length - 1, lanes))]!
}

function colStartClass(lane: number): string {
  return COL_STARTS[Math.max(0, Math.min(COL_STARTS.length - 1, lane))]!
}

const props = defineProps<{
  days: string[]
  rows: Map<string, Appointment[]>
  zone?: string
  palette?: Palette
  query?: Record<string, string | undefined>
}>()
defineEmits<{ select: [item: Appointment] }>()

const today = dayKey(new Date())
const mdQuery = typeof window === 'undefined' ? undefined : window.matchMedia('(min-width: 48rem)')
const isDesktopView = ref(Boolean(mdQuery?.matches))
function syncViewport() {
  isDesktopView.value = Boolean(mdQuery?.matches)
}
const locationSearch = ref(typeof window === 'undefined' ? '' : window.location.search)
function syncSearch() {
  if (typeof window !== 'undefined') locationSearch.value = window.location.search
}
const mobileDay = ref(props.days.includes(today) ? today : (props.days[0] ?? today))
watch(
  () => props.days,
  (next) => {
    if (!next.includes(mobileDay.value)) {
      mobileDay.value = next.includes(today) ? today : (next[0] ?? today)
    }
  },
)
onMounted(() => {
  syncSearch()
  syncViewport()
  mdQuery?.addEventListener('change', syncViewport)
  window.addEventListener('popstate', syncSearch)
})
onUnmounted(() => {
  mdQuery?.removeEventListener('change', syncViewport)
  if (typeof window !== 'undefined') window.removeEventListener('popstate', syncSearch)
})
watch([() => props.days, () => props.rows], syncSearch)

const safeZone = computed(() =>
  props.zone && validZone(props.zone)
    ? props.zone
    : Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC',
)
const time = computed(() => getDateTimeFormatter('de-DE', { timeStyle: 'short', timeZone: safeZone.value }))
const clockPartsFmt = computed(() =>
  getDateTimeFormatter('en-US', {
    timeZone: safeZone.value,
    hourCycle: 'h23',
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  }),
)
const weekdayFmt = getDateTimeFormatter('de', { weekday: 'short', timeZone: 'UTC' })

function zonedParts(iso: string) {
  const date = new Date(iso)
  if (!Number.isFinite(date.getTime())) return null
  let year = ''
  let month = ''
  let day = ''
  let hour = 0
  let minute = 0
  for (const part of clockPartsFmt.value.formatToParts(date)) {
    if (part.type === 'year') year = part.value
    else if (part.type === 'month') month = part.value
    else if (part.type === 'day') day = part.value
    else if (part.type === 'hour') hour = part.value === '24' ? 0 : Number(part.value)
    else if (part.type === 'minute') minute = Number(part.value)
  }
  return { dayKey: `${year}-${month}-${day}`, minutes: hour * 60 + minute }
}

function spanMinutesForDay(item: Appointment, dayIso: string): { start: number; end: number } {
  const s = zonedParts(item.start)
  const e = zonedParts(item.end)
  if (!s || !e) return { start: DEFAULT_START_HOUR * 60, end: (DEFAULT_START_HOUR + 1) * 60 }
  const startMin = s.dayKey < dayIso ? 0 : s.dayKey > dayIso ? 24 * 60 : s.minutes
  const endMin = e.dayKey > dayIso ? 24 * 60 : e.dayKey < dayIso ? 0 : e.minutes
  const clampedStart = Math.max(0, Math.min(24 * 60 - 30, startMin))
  const clampedEnd = Math.max(clampedStart + 30, Math.min(24 * 60, endMin))
  return { start: clampedStart, end: clampedEnd }
}

const hourRange = computed(() => {
  let startHour = DEFAULT_START_HOUR
  let endHour = DEFAULT_END_HOUR
  for (const dayIso of props.days) {
    for (const item of props.rows.get(dayIso) ?? []) {
      const span = spanMinutesForDay(item, dayIso)
      startHour = Math.min(startHour, Math.floor(span.start / 60))
      endHour = Math.max(endHour, Math.ceil(span.end / 60))
    }
  }
  startHour = Math.max(0, startHour)
  endHour = Math.min(24, Math.max(startHour + 1, endHour))
  return { startHour, endHour }
})

const hours = computed(() => {
  const list: number[] = []
  for (let h = hourRange.value.startHour; h < hourRange.value.endHour; h++) list.push(h)
  return list
})

interface PositionedEvent {
  key: string
  item: Appointment
  tone: (typeof tones)[keyof typeof tones]
  offsetSlot: number
  spanSlots: number
  lane: number
  timeRange: string
}

interface EventCluster {
  key: string
  startSlot: number
  spanSlots: number
  lanes: number
  events: PositionedEvent[]
}

function layoutDayClusters(items: Appointment[], dayIso: string): EventCluster[] {
  const gridStartMin = hourRange.value.startHour * 60
  const totalSlots = Math.min(MAX_SLOTS, hours.value.length * SLOTS_PER_HOUR)
  const raw = items
    .map((item) => {
      const span = spanMinutesForDay(item, dayIso)
      const startSlot = Math.max(
        0,
        Math.min(totalSlots - 2, Math.floor((span.start - gridStartMin) / SLOT_MINUTES)),
      )
      const endSlot = Math.max(
        startSlot + 2,
        Math.min(totalSlots, Math.ceil((span.end - gridStartMin) / SLOT_MINUTES)),
      )
      return {
        item,
        tone: tones[tone(item, props.palette)],
        startSlot,
        endSlot,
      }
    })
    .sort((a, b) => a.startSlot - b.startSlot || b.endSlot - a.endSlot)

  // Greedy lane assignment within connected overlap clusters so simultaneous events stay clickable.
  const clusters: EventCluster[] = []
  let cluster: Array<{
    item: Appointment
    tone: (typeof tones)[keyof typeof tones]
    startSlot: number
    endSlot: number
    lane: number
  }> = []
  let clusterStart = 0
  let clusterEnd = -1
  let laneEnds: number[] = []

  const flushCluster = () => {
    if (!cluster.length) return
    const lanes = Math.min(CLUSTER_COLS.length - 1, Math.max(1, laneEnds.length))
    clusters.push({
      key: `${dayIso}-cluster-${clusterStart}-${clusters.length}`,
      startSlot: clusterStart,
      spanSlots: Math.max(2, clusterEnd - clusterStart),
      lanes,
      events: cluster.map((entry) => ({
        key: (entry.item.job ? 'job-' : '') + entry.item.id,
        item: entry.item,
        tone: entry.tone,
        offsetSlot: entry.startSlot - clusterStart,
        spanSlots: Math.max(2, entry.endSlot - entry.startSlot),
        lane: entry.lane,
        timeRange: `${time.value.format(new Date(entry.item.start))}–${time.value.format(new Date(entry.item.end))}`,
      })),
    })
    cluster = []
    laneEnds = []
    clusterEnd = -1
  }

  for (const entry of raw) {
    if (cluster.length && entry.startSlot >= clusterEnd) flushCluster()
    if (!cluster.length) clusterStart = entry.startSlot
    let lane = laneEnds.findIndex((endSlot) => endSlot <= entry.startSlot)
    if (lane === -1) {
      lane = laneEnds.length
      laneEnds.push(entry.endSlot)
    } else {
      laneEnds[lane] = entry.endSlot
    }
    cluster.push({ ...entry, lane })
    clusterEnd = Math.max(clusterEnd, entry.endSlot)
  }
  flushCluster()
  return clusters
}

function dayLink(key: string) {
  const merged: Record<string, string> = {}
  if (locationSearch.value) {
    for (const [k, v] of new URLSearchParams(locationSearch.value)) {
      if (v) merged[k] = v
    }
  }
  if (props.query) {
    for (const [k, v] of Object.entries(props.query)) {
      if (v === undefined) delete merged[k]
      else merged[k] = v
    }
  }
  merged.day = key
  merged.view = 'week'
  return { path: '/calendar', query: merged }
}

const columns = computed(() =>
  props.days.map((key) => {
    const parsed = parseCivilDate(key)
    const weekday = parsed
      ? weekdayFmt.format(new Date(Date.UTC(parsed.year, parsed.month - 1, parsed.day)))
      : ''
    const isoDay = parsed ? getISODay(new Date(parsed.year, parsed.month - 1, parsed.day, 12)) : 0
    const rawItems = props.rows.get(key) ?? []
    const items = [...rawItems]
      .sort((a, b) => Date.parse(a.start) - Date.parse(b.start))
      .map((item) => ({
        key: (item.job ? 'job-' : '') + item.id,
        item,
        tone: tones[tone(item, props.palette)],
        timeRange: `${time.value.format(new Date(item.start))}–${time.value.format(new Date(item.end))}`,
      }))
    return {
      key,
      weekday,
      number: parsed?.day ?? 0,
      weekend: isoDay >= 6,
      items,
      clusters: layoutDayClusters(rawItems, key),
    }
  }),
)

const activeMobileColumn = computed(
  () => columns.value.find((col) => col.key === mobileDay.value) ?? columns.value[0],
)
</script>
<template>
  <div
    class="min-w-0 overflow-hidden rounded-2xl border border-t-4 border-hairline border-t-calendar-mint bg-default shadow-xs"
    role="group"
    aria-label="Wochenansicht"
  >
    <!-- Mobile (390px): compact 7-day strip + readable vertical day schedule -->
    <div class="grid md:hidden">
      <div class="grid grid-cols-7 gap-px border-b border-hairline bg-hairline">
        <UButton
          v-for="column in columns"
          :key="'m-' + column.key"
          type="button"
          color="neutral"
          variant="ghost"
          class="grid h-auto min-h-14 min-w-0 justify-items-center gap-0.5 rounded-none px-0.5 py-1.5"
          :class="
            column.key === activeMobileColumn?.key
              ? 'bg-primary/10'
              : column.weekend
                ? 'bg-surface-muted/40'
                : 'bg-default'
          "
          :aria-pressed="column.key === activeMobileColumn?.key"
          :aria-label="
            column.key + ' · ' + column.items.length + (column.items.length === 1 ? ' Termin' : ' Termine')
          "
          @click="mobileDay = column.key"
        >
          <span
            class="text-[0.65rem] font-semibold tracking-wider uppercase"
            :class="column.weekend ? 'text-calendar-peach' : 'text-muted'"
            >{{ column.weekday }}</span
          >
          <span
            class="grid size-7 place-items-center rounded-full text-xs font-semibold tabular-nums"
            :class="
              column.key === today
                ? 'bg-primary text-inverted shadow-sm'
                : column.key === activeMobileColumn?.key
                  ? 'ring-1 ring-primary text-default'
                  : 'text-default'
            "
            >{{ column.number }}</span
          >
          <span v-if="column.items.length" class="flex flex-wrap justify-center gap-0.5" aria-hidden="true">
            <span
              v-for="entry in column.items.slice(0, 3)"
              :key="'dot-' + entry.key"
              class="size-1.5 rounded-full"
              :class="entry.tone.dot"
            />
          </span>
        </UButton>
      </div>
      <section
        v-if="activeMobileColumn"
        class="grid gap-2 p-3"
        :aria-label="activeMobileColumn.key + ' · Tagesprogramm'"
      >
        <div class="flex items-center justify-between gap-2">
          <h3 class="font-display text-sm font-semibold tabular-nums">
            {{ activeMobileColumn.weekday }}, {{ activeMobileColumn.number }}.
          </h3>
          <NuxtLink
            :to="dayLink(activeMobileColumn.key)"
            class="text-xs font-medium text-primary underline-offset-2 hover:underline"
          >
            {{ activeMobileColumn.items.length }}
            {{ activeMobileColumn.items.length === 1 ? 'Termin' : 'Termine' }}
          </NuxtLink>
        </div>
        <p v-if="!activeMobileColumn.items.length" class="py-3 text-xs text-muted">
          Keine Termine an diesem Tag.
        </p>
        <ul v-else class="grid gap-2">
          <li v-for="entry in activeMobileColumn.items" :key="'mob-' + entry.key">
            <UButton
              type="button"
              color="neutral"
              variant="ghost"
              class="grid h-auto min-h-11 w-full min-w-0 justify-items-start gap-0.5 rounded-xl border-l-[3px] px-3 py-2 text-left text-xs whitespace-normal text-default"
              :class="entry.tone.chip"
              :aria-label="`${entry.timeRange} ${entry.item.title}`"
              @click="$emit('select', entry.item)"
            >
              <time class="font-mono text-[0.7rem] text-muted tabular-nums" :datetime="entry.item.start">{{
                entry.timeRange
              }}</time>
              <span class="font-medium wrap-anywhere">{{ entry.item.title }}</span>
            </UButton>
          </li>
        </ul>
      </section>
    </div>

    <!-- Desktop (md+): real hourly time grid with overlap lanes -->
    <div class="hidden min-w-0 overflow-x-auto md:block">
      <div class="min-w-[44rem]">
        <div
          class="grid grid-cols-[3.5rem_repeat(7,minmax(0,1fr))] gap-px border-b border-hairline bg-hairline"
        >
          <div class="bg-surface-muted/40" aria-hidden="true" />
          <div
            v-for="column in columns"
            :key="'hdr-' + column.key"
            class="grid justify-items-center gap-0.5 px-1 py-2"
            :class="column.weekend ? 'bg-surface-muted/40' : 'bg-default'"
          >
            <NuxtLink
              :to="dayLink(column.key)"
              :tabindex="isDesktopView ? -1 : undefined"
              class="grid justify-items-center gap-0.5 rounded-lg focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none md:pointer-events-none"
              :aria-label="
                column.key +
                ' · ' +
                column.items.length +
                (column.items.length === 1 ? ' Termin' : ' Termine')
              "
              @focus="syncSearch"
              @pointerdown="syncSearch"
            >
              <span
                class="text-[0.7rem] font-semibold tracking-wider uppercase"
                :class="column.weekend ? 'text-calendar-peach' : 'text-muted'"
                >{{ column.weekday }}</span
              >
              <span
                class="grid size-8 place-items-center rounded-full text-sm font-semibold tabular-nums"
                :class="column.key === today ? 'bg-primary text-inverted shadow-sm' : 'text-default'"
                >{{ column.number }}</span
              >
            </NuxtLink>
          </div>
        </div>
        <div class="grid grid-cols-[3.5rem_repeat(7,minmax(0,1fr))] gap-px bg-hairline">
          <div class="grid auto-rows-[0.75rem] grid-cols-1 bg-surface-muted/30" aria-hidden="true">
            <div
              v-for="(hour, idx) in hours"
              :key="'lbl-' + hour"
              class="col-start-1 row-span-4 flex justify-end border-t border-hairline/70 pt-0.5 pr-1.5 font-mono text-[0.65rem] text-muted tabular-nums"
              :class="rowStartClass(idx * SLOTS_PER_HOUR)"
            >
              {{ String(hour).padStart(2, '0') }}:00
            </div>
          </div>
          <section
            v-for="column in columns"
            :key="column.key"
            class="grid min-w-0 auto-rows-[0.75rem] grid-cols-1"
            :class="column.weekend ? 'bg-surface-muted/40' : 'bg-default'"
            :aria-label="
              column.key + ' · ' + column.items.length + (column.items.length === 1 ? ' Termin' : ' Termine')
            "
          >
            <div
              v-for="(hour, idx) in hours"
              :key="'line-' + column.key + '-' + hour"
              class="pointer-events-none col-start-1 row-span-4 border-t border-hairline/60"
              :class="rowStartClass(idx * SLOTS_PER_HOUR)"
              aria-hidden="true"
            />
            <div
              v-for="cluster in column.clusters"
              :key="cluster.key"
              class="pointer-events-none z-10 col-start-1 grid min-w-0 auto-rows-[0.75rem] gap-x-0.5 px-0.5"
              :class="[
                rowStartClass(cluster.startSlot),
                rowSpanClass(cluster.spanSlots),
                clusterColsClass(cluster.lanes),
              ]"
            >
              <UButton
                v-for="entry in cluster.events"
                :key="entry.key"
                type="button"
                color="neutral"
                variant="ghost"
                class="pointer-events-auto my-px grid h-auto min-h-0 min-w-0 content-start justify-items-start overflow-hidden rounded-lg border-l-[3px] px-1.5 py-0.5 text-left text-[0.68rem] leading-tight whitespace-normal text-default shadow-2xs"
                :class="[
                  entry.tone.chip,
                  colStartClass(entry.lane),
                  rowStartClass(entry.offsetSlot),
                  rowSpanClass(entry.spanSlots),
                ]"
                :aria-label="`Details: ${entry.timeRange} ${entry.item.title}`"
                @click="$emit('select', entry.item)"
              >
                <time
                  class="truncate font-mono text-[0.65rem] text-muted tabular-nums"
                  :datetime="entry.item.start"
                  >{{ entry.timeRange }}</time
                >
                <span class="line-clamp-2 font-medium wrap-anywhere">{{ entry.item.title }}</span>
              </UButton>
            </div>
          </section>
        </div>
      </div>
    </div>
  </div>
</template>
