<script lang="ts">
const endDate = new Intl.DateTimeFormat('de-DE', { day: 'numeric', month: 'short' })
const time = new Intl.DateTimeFormat('de-DE', { timeStyle: 'short' })
</script>
<script setup lang="ts">
import { ArrowUpRight, CalendarCheck, GraduationCap } from 'lucide-vue-next'
import type { Appointment } from '~/lib/agenda'
const props = defineProps<{ item: Appointment; course?: boolean }>()
import { computed } from 'vue'
const start = computed(() => new Date(props.item.start))
const end = computed(() => new Date(props.item.end))
</script>
<template>
  <span class="grid shrink-0 gap-1 text-center font-mono text-xs tabular-nums">
    <time class="font-semibold" :datetime="item.start">{{ time.format(start) }}</time>
    <time class="text-muted-foreground" :datetime="item.end">
      <span v-if="end.toDateString() !== start.toDateString()">{{ endDate.format(end) }} </span>
      {{ time.format(end) }}
    </time>
  </span>
  <span class="grid min-w-0 grow gap-1 border-l-2 border-calendar pl-3 wrap-anywhere">
    <span class="flex items-center gap-1.5 text-xs text-muted-foreground">
      <component :is="course ? GraduationCap : CalendarCheck" aria-hidden="true" class="text-calendar" />
      {{ course ? 'Kurs' : item.job ? 'Auftrag' : item.published ? 'Veranstaltung' : 'Privat' }}
    </span>
    <span class="font-semibold"><span v-if="course" class="sr-only">Kurs öffnen </span>{{ item.title }}</span>
    <span v-if="item.context" class="text-xs font-normal text-muted-foreground">{{ item.context }}</span>
    <span v-if="item.topics?.length" class="text-xs font-normal text-muted-foreground">{{
      item.topics.join(' · ')
    }}</span>
  </span>
  <ArrowUpRight aria-hidden="true" class="shrink-0 text-muted-foreground" />
</template>
