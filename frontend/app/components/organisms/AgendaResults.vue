<script setup lang="ts">
import { computed } from 'vue'
import { AlertTriangle } from 'lucide-vue-next'
import type { Appointment } from '~/lib/agenda'
import type { Palette } from '~/lib/agenda-display'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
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
</script>
<template>
  <Alert v-if="warning" tone="warning" role="alert" class="flex flex-wrap items-center justify-between gap-3">
    <span class="flex min-w-0 items-start gap-2">
      <AlertTriangle class="mt-0.5 size-4 shrink-0" aria-hidden="true" />
      <span>{{ warning }}</span>
    </span>
    <Button v-if="warningCanRetry" variant="outline" size="sm" @click="emit('retry')">
      Erneut versuchen
    </Button>
  </Alert>
  <p v-if="status === 'loading' && items.length" role="status" class="text-sm text-muted-foreground">
    Weitere Termine werden geladen …
  </p>
  <AsyncState
    v-else-if="status && (status !== 'loading' || (!showGrid && !items.length))"
    :state="status"
    :message="message"
    @retry="emit('retry')"
  />
  <div v-if="showGrid" class="relative min-w-0" :aria-busy="showProgressBar || undefined">
    <div
      v-if="showProgressBar"
      role="progressbar"
      aria-label="Termine werden geladen"
      class="pointer-events-none absolute inset-x-0 top-0 z-20 h-0.5 overflow-hidden rounded-t-2xl bg-calendar/20"
    >
      <div class="h-full w-full animate-pulse bg-calendar" />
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
    class="relative h-0.5 overflow-hidden rounded-full bg-calendar/20"
  >
    <div class="h-full w-full animate-pulse bg-calendar" />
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
    :message="monthly ? 'Keine passenden Termine an diesem Tag.' : 'Keine passenden Termine in dieser Woche.'"
  />
</template>
