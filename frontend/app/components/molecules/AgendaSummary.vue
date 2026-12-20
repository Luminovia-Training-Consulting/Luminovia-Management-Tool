<script lang="ts">
const time = new Intl.DateTimeFormat('de-DE', { timeStyle: 'short' })
</script>
<script setup lang="ts">
import { ArrowUpRight, CalendarCheck, GraduationCap } from 'lucide-vue-next'
import type { Appointment } from '~/lib/agenda'
defineProps<{ item: Appointment; course?: boolean }>()
</script>
<template>
  <component :is="course ? GraduationCap : CalendarCheck" aria-hidden="true" class="shrink-0 text-calendar" />
  <time class="shrink-0 text-xs" :datetime="item.start">{{ time.format(new Date(item.start)) }}</time>
  <span class="min-w-0 grow border-l-2 border-calendar pl-3 wrap-anywhere">
    <span v-if="course" class="sr-only">Kurs öffnen </span>{{ item.title }}
  </span>
  <ArrowUpRight aria-hidden="true" class="shrink-0 text-muted-foreground" />
</template>
