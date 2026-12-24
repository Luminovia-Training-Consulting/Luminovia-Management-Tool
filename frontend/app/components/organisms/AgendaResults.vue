<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
import type { Appointment } from '~/lib/agenda'
import type { Palette } from '~/lib/agenda-display'
import AsyncState from '~/components/molecules/AsyncState.vue'
import AgendaList from '~/components/organisms/AgendaList.vue'
import AgendaMonth from '~/components/organisms/AgendaMonth.vue'
const AgendaWeek = defineAsyncComponent(() => import('~/components/organisms/AgendaWeek.vue'))

defineProps<{
  status?: 'loading' | 'unavailable' | 'denied' | 'empty'
  message?: string
  monthly: boolean
  compact?: boolean
  hideList?: boolean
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
</script>
<template>
  <p v-if="status === 'loading' && items.length" role="status" class="text-sm text-muted-foreground">
    Weitere Termine werden geladen …
  </p>
  <AsyncState v-else-if="status" :state="status" :message="message" @retry="emit('retry')" />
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
  <AgendaList
    v-if="!hideList && display.length"
    :compact="compact"
    :zone="zone"
    :items="display"
    :palette="palette"
    @select="emit('select', $event)"
  />
  <AsyncState
    v-else-if="!hideList && !status && items.length"
    state="empty"
    :message="monthly ? 'Keine passenden Termine an diesem Tag.' : 'Keine passenden Termine in dieser Woche.'"
  />
</template>
