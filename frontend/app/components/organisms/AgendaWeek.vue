<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { getISODay } from 'date-fns'
import { parseCivilDate } from '../../../shared/courses/instants'
import { dayKey, type Appointment } from '~/lib/agenda'
import { tone, tones, type Palette } from '~/lib/agenda-display'
import { getDateTimeFormatter } from '~/lib/format-cache'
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
const time = computed(() => getDateTimeFormatter('de-DE', { timeStyle: 'short', timeZone: props.zone }))
const weekdayFmt = getDateTimeFormatter('de', { weekday: 'short', timeZone: 'UTC' })
const columns = computed(() =>
  props.days.map((key) => {
    const parsed = parseCivilDate(key)
    const weekday = parsed
      ? weekdayFmt.format(new Date(Date.UTC(parsed.year, parsed.month - 1, parsed.day)))
      : ''
    const isoDay = parsed ? getISODay(new Date(parsed.year, parsed.month - 1, parsed.day, 12)) : 0
    return {
      key,
      weekday,
      number: parsed?.day ?? 0,
      weekend: isoDay >= 6,
      items: (props.rows.get(key) ?? []).map((item) => ({ item, tone: tones[tone(item, props.palette)] })),
    }
  }),
)
</script>
<template>
  <div
    class="min-w-0 overflow-hidden rounded-2xl border border-t-4 border-hairline border-t-calendar-mint bg-card shadow-xs"
    role="group"
    aria-label="Wochenansicht"
  >
    <div class="grid grid-cols-7 gap-px bg-hairline">
      <section
        v-for="column in columns"
        :key="column.key"
        class="grid min-w-0 content-start gap-1.5 px-1 pt-2 pb-3 md:min-h-56 md:px-1.5"
        :class="column.weekend ? 'bg-surface-muted/40' : 'bg-card'"
        :aria-label="
          column.key + ' · ' + column.items.length + (column.items.length === 1 ? ' Termin' : ' Termine')
        "
      >
        <NuxtLink
          :to="dayLink(column.key)"
          :tabindex="isDesktopView ? -1 : undefined"
          class="grid justify-items-center gap-1 rounded-lg pb-1 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none md:pointer-events-none"
          :aria-label="
            column.key +
            ' fokussieren · ' +
            column.items.length +
            (column.items.length === 1 ? ' Termin' : ' Termine')
          "
          @focus="syncSearch"
          @pointerdown="syncSearch"
        >
          <span
            class="text-[0.7rem] font-semibold tracking-wider uppercase"
            :class="column.weekend ? 'text-calendar-peach' : 'text-muted-foreground'"
            >{{ column.weekday }}</span
          >
          <span
            class="grid size-8 place-items-center rounded-full text-sm font-semibold tabular-nums"
            :class="column.key === today ? 'bg-primary text-primary-foreground shadow-sm' : 'text-foreground'"
            >{{ column.number }}</span
          >
          <span
            v-if="column.items.length"
            class="flex flex-wrap justify-center gap-0.5 md:hidden"
            aria-hidden="true"
          >
            <span
              v-for="entry in column.items.slice(0, 4)"
              :key="(entry.item.job ? 'job-' : '') + entry.item.id"
              class="size-1.5 rounded-full"
              :class="entry.tone.dot"
            />
          </span>
        </NuxtLink>
        <UButton
          v-for="entry in column.items"
          :key="(entry.item.job ? 'job-' : '') + entry.item.id"
          type="button"
          color="neutral"
          variant="ghost"
          class="hidden h-auto min-h-0 min-w-0 justify-start rounded-lg border-l-[3px] px-1.5 py-1 text-left text-[0.7rem] leading-tight whitespace-normal text-foreground md:grid"
          :class="entry.tone.chip"
          :aria-label="'Details: ' + entry.item.title"
          @click="$emit('select', entry.item)"
        >
          <time class="font-mono text-muted-foreground tabular-nums" :datetime="entry.item.start">{{
            time.format(new Date(entry.item.start))
          }}</time>
          <span class="line-clamp-3 font-medium wrap-anywhere">{{ entry.item.title }}</span>
        </UButton>
      </section>
    </div>
  </div>
</template>
