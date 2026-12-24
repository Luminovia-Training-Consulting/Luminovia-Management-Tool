<script setup lang="ts">
import { computed } from 'vue'
import type { Appointment } from '~/lib/agenda'
const props = defineProps<{
  item: Appointment
  course?: boolean
  accent: string
  time: Intl.DateTimeFormat
  endDate: Intl.DateTimeFormat
}>()
const start = computed(() => new Date(props.item.start))
const end = computed(() => new Date(props.item.end))
</script>
<template>
  <span
    class="grid shrink-0 gap-1 rounded-xl bg-surface-muted/70 px-2 py-1.5 text-center font-mono text-xs tabular-nums"
  >
    <time class="font-semibold" :datetime="item.start">{{ time.format(start) }}</time>
    <time class="text-muted-foreground" :datetime="item.end">
      <span v-if="endDate.format(end) !== endDate.format(start)">{{ endDate.format(end) }} </span>
      {{ time.format(end) }}
    </time>
  </span>
  <span class="grid min-w-0 grow gap-1 border-l-2 pl-3 wrap-anywhere" :class="accent">
    <span
      class="flex w-fit items-center gap-1.5 rounded-full bg-calendar/10 px-2 py-0.5 text-[0.7rem] font-semibold tracking-wide text-muted-foreground uppercase"
    >
      <UIcon
        :name="course ? 'i-lucide-graduation-cap' : 'i-lucide-calendar-check'"
        aria-hidden="true"
        class="size-3.5 text-calendar"
      />
      {{ course ? 'Kurs' : item.job ? 'Auftrag' : item.published ? 'Veranstaltung' : 'Privat' }}
    </span>
    <span class="font-semibold"><span v-if="course" class="sr-only">Kurs öffnen </span>{{ item.title }}</span>
    <span v-if="item.context" class="text-xs font-normal text-muted-foreground">{{ item.context }}</span>
    <span v-if="item.topics?.length" class="text-xs font-normal text-muted-foreground">{{
      item.topics.join(' · ')
    }}</span>
  </span>
  <UIcon name="i-lucide-arrow-up-right" aria-hidden="true" class="size-4 shrink-0 text-muted-foreground" />
</template>
