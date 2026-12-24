<script setup lang="ts">
import { computed } from 'vue'
import { getISODay } from 'date-fns'
import { parseCivilDate } from '../../../shared/courses/instants'
import { dayKey, type Appointment } from '~/lib/agenda'
import { tone, tones, type Palette } from '~/lib/agenda-display'
const props = defineProps<{
  day: string
  days: string[]
  rows: Map<string, Appointment[]>
  palette?: Palette
  selected?: Appointment
}>()
defineEmits<{ select: [day: string]; open: [item: Appointment, day: string] }>()
const weekdays = ['Mo', 'Di', 'Mi', 'Do', 'Fr', 'Sa', 'So']
const today = dayKey(new Date())
const offset = computed(() => {
  const parsed = props.days[0] ? parseCivilDate(props.days[0]) : null
  return parsed ? getISODay(new Date(parsed.year, parsed.month - 1, parsed.day, 12)) - 1 : 0
})
const trailing = computed(() => (7 - ((offset.value + props.days.length) % 7)) % 7)
const cells = computed(() =>
  props.days.map((key, index) => {
    const items = props.rows.get(key) ?? []
    return {
      key,
      number: index + 1,
      weekend: (offset.value + index) % 7 >= 5,
      items,
      chips: items.slice(0, 3).map((item) => ({ item, tone: tones[tone(item, props.palette)] })),
    }
  }),
)
function isSelectedChip(item: Appointment) {
  return Boolean(
    props.selected && props.selected.id === item.id && Boolean(props.selected.job) === Boolean(item.job),
  )
}
function description(key: string) {
  const count = props.rows.get(key)?.length ?? 0
  return key + ' · ' + count + (count === 1 ? ' Termin' : ' Termine')
}
</script>
<template>
  <div
    class="min-w-0 overflow-hidden rounded-2xl border border-t-4 border-hairline border-t-calendar bg-card shadow-xs"
    role="group"
    aria-label="Monatsansicht"
  >
    <div class="grid grid-cols-7 border-b border-hairline bg-calendar/10" aria-hidden="true">
      <span
        v-for="(name, index) in weekdays"
        :key="name"
        class="py-2.5 text-center text-[0.7rem] font-semibold tracking-wider uppercase sm:text-xs"
        :class="index >= 5 ? 'text-calendar-peach' : 'text-muted-foreground'"
        >{{ name }}</span
      >
    </div>
    <div class="grid grid-cols-7 gap-px bg-hairline">
      <span v-for="n in offset" :key="'lead-' + n" class="bg-surface-muted/60" aria-hidden="true" />
      <div
        v-for="cell in cells"
        :key="cell.key"
        class="relative grid min-h-16 min-w-0 grid-cols-1 content-start gap-1 px-1 py-1.5 text-xs sm:min-h-20 md:min-h-28 md:px-1.5"
        :class="[
          cell.weekend ? 'bg-surface-muted/40' : 'bg-card',
          day === cell.key ? 'bg-calendar/10 ring-2 ring-calendar ring-inset' : '',
        ]"
      >
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          :aria-pressed="day === cell.key"
          :aria-label="description(cell.key)"
          :aria-current="cell.key === today ? 'date' : undefined"
          class="absolute inset-0 h-auto min-h-0 rounded-none p-0 hover:bg-calendar/15 focus-visible:z-10"
          @click="$emit('select', cell.key)"
        />
        <span
          class="pointer-events-none grid size-7 place-items-center justify-self-center rounded-full text-sm font-semibold tabular-nums md:justify-self-start"
          :class="
            cell.key === today
              ? 'bg-primary text-primary-foreground shadow-sm'
              : cell.weekend
                ? 'text-muted-foreground'
                : 'text-foreground'
          "
          aria-hidden="true"
          >{{ cell.number }}</span
        >
        <span
          v-if="cell.items.length"
          class="pointer-events-none flex flex-wrap justify-center gap-0.5 md:hidden"
          aria-hidden="true"
        >
          <span
            v-for="chip in cell.chips"
            :key="(chip.item.job ? 'job-' : '') + chip.item.id"
            class="size-1.5 rounded-full"
            :class="chip.tone.dot"
          />
        </span>
        <UButton
          v-for="chip in cell.chips"
          :key="(chip.item.job ? 'job-' : '') + chip.item.id"
          type="button"
          color="neutral"
          variant="ghost"
          class="relative z-10 hidden h-auto min-h-0 min-w-0 justify-start truncate rounded-md border-l-[3px] px-1.5 py-0.5 text-left text-[0.7rem] leading-tight font-medium text-foreground md:block"
          :class="[chip.tone.chip, isSelectedChip(chip.item) ? 'ring-2 ring-primary/60' : '']"
          :aria-label="'Details: ' + chip.item.title"
          :aria-pressed="isSelectedChip(chip.item)"
          @click="$emit('open', chip.item, cell.key)"
          >{{ chip.item.title }}</UButton
        >
        <span
          v-if="cell.items.length > 3"
          class="pointer-events-none hidden px-1.5 text-left text-[0.7rem] font-medium text-muted-foreground md:block"
          >+{{ cell.items.length - 3 }} weitere</span
        >
      </div>
      <span v-for="n in trailing" :key="'trail-' + n" class="bg-surface-muted/60" aria-hidden="true" />
    </div>
  </div>
</template>
