<script setup lang="ts">
import { computed } from 'vue'
import { DateTime } from 'luxon'
import type { Appointment } from '~/lib/agenda'
import { accent, type Palette } from '~/lib/agenda-display'
import Button from '~/components/ui/Button.vue'
const props = defineProps<{
  day: string
  days: string[]
  rows: Map<string, Appointment[]>
  palette?: Palette
}>()
defineEmits<{ select: [day: string] }>()
const offset = computed(() => DateTime.fromISO(props.days[0]!, { zone: 'UTC' }).weekday - 1)
function description(key: string) {
  const count = props.rows.get(key)?.length ?? 0
  return key + ' · ' + count + (count === 1 ? ' Termin' : ' Termine')
}
</script>
<template>
  <div
    class="grid min-w-0 grid-cols-7 gap-1 rounded-xl border bg-card p-1.5 sm:p-3"
    role="group"
    aria-label="Monatsansicht"
  >
    <span
      v-for="name in ['Mo', 'Di', 'Mi', 'Do', 'Fr', 'Sa', 'So']"
      :key="name"
      class="py-2 text-center text-xs text-muted-foreground"
      >{{ name }}</span
    >
    <span v-for="n in offset" :key="n" aria-hidden="true" />
    <Button
      v-for="(key, index) in days"
      :key="key"
      :aria-pressed="day === key"
      :aria-label="description(key)"
      variant="ghost"
      class="grid h-auto min-h-14 min-w-0 grid-cols-1 content-start justify-stretch gap-1 rounded-lg border px-0.5 py-2 text-xs md:min-h-24 md:px-2"
      :class="day === key ? 'border-primary bg-secondary text-foreground' : 'border-hairline'"
      @click="$emit('select', key)"
    >
      <span class="font-semibold tabular-nums">{{ index + 1 }}</span>
      <span v-if="rows.get(key)?.length" class="text-calendar md:hidden">{{ rows.get(key)?.length }}</span>
      <span
        v-for="item in rows.get(key)?.slice(0, 2)"
        :key="item.id"
        class="hidden truncate border-l-2 pl-1.5 text-left md:block"
        :class="accent(item, palette)"
        >{{ item.title }}</span
      >
      <span v-if="(rows.get(key)?.length ?? 0) > 2" class="hidden text-muted-foreground md:block"
        >+{{ (rows.get(key)?.length ?? 0) - 2 }}</span
      >
    </Button>
  </div>
</template>
