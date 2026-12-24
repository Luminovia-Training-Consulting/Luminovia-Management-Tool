<script setup lang="ts">
import { CalendarDays, CalendarRange, ChevronLeft, ChevronRight, Plus } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
const props = defineProps<{ label: string; day: string; monthly?: boolean }>()
const shared = defineModel<boolean>('shared', { required: true })
const emit = defineEmits<{
  move: [number]
  jump: [day: string]
  create: []
  toggle: []
  prefetch: [number]
}>()
function show(month: boolean) {
  if (month !== !!props.monthly) emit('toggle')
}
</script>
<template>
  <div class="grid min-w-0 gap-3 lg:grid-cols-[auto_minmax(0,1fr)_auto] lg:items-center">
    <div class="flex flex-wrap items-center justify-center gap-1.5 lg:justify-start">
      <Button
        variant="outline"
        size="icon"
        class="size-10 rounded-xl bg-card"
        :aria-label="monthly ? 'Vorheriger Monat' : 'Vorherige Woche'"
        @pointerenter="emit('prefetch', -1)"
        @focus="emit('prefetch', -1)"
        @click="$emit('move', -1)"
        ><ChevronLeft /></Button
      ><Button variant="outline" class="h-10 rounded-xl bg-card px-4" @click="$emit('move', 0)">Heute</Button
      ><Button
        variant="outline"
        size="icon"
        class="size-10 rounded-xl bg-card"
        :aria-label="monthly ? 'Nächster Monat' : 'Nächste Woche'"
        @pointerenter="emit('prefetch', 1)"
        @focus="emit('prefetch', 1)"
        @click="$emit('move', 1)"
        ><ChevronRight
      /></Button>
      <Input
        type="date"
        class="h-10 w-auto max-w-full rounded-xl bg-card"
        :model-value="day"
        aria-label="Startdatum auswählen"
        @change="$emit('jump', ($event.target as HTMLInputElement).value)"
      />
    </div>
    <h2
      class="text-center font-display text-xl font-bold tracking-tight capitalize wrap-anywhere sm:text-2xl"
      aria-live="polite"
    >
      {{ label }}
    </h2>
    <div
      role="group"
      aria-label="Kalenderzeitraum"
      class="grid w-full grid-cols-2 gap-1 justify-self-center rounded-2xl border border-hairline bg-calendar/10 p-1 sm:w-fit lg:justify-self-end"
    >
      <Button
        class="h-auto min-h-9 min-w-0 rounded-xl px-3 py-1.5 text-xs whitespace-normal sm:text-sm sm:whitespace-nowrap"
        :variant="monthly ? 'default' : 'ghost'"
        :aria-pressed="!!monthly"
        aria-label="Monatsansicht"
        @click="show(true)"
        ><CalendarDays aria-hidden="true" />Monat</Button
      >
      <Button
        class="h-auto min-h-9 min-w-0 rounded-xl px-3 py-1.5 text-xs whitespace-normal sm:text-sm sm:whitespace-nowrap"
        :variant="monthly ? 'ghost' : 'default'"
        :aria-pressed="!monthly"
        aria-label="Wochenansicht"
        @click="show(false)"
        ><CalendarRange aria-hidden="true" />Woche</Button
      >
    </div>
  </div>
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div
      role="group"
      aria-label="Kalenderansicht"
      class="flex w-full max-w-full flex-wrap gap-1 rounded-2xl border border-hairline bg-card/70 p-1 sm:inline-flex sm:w-fit"
    >
      <Button
        class="h-auto min-h-9 min-w-0 flex-1 rounded-xl px-3 py-1.5 text-center text-xs leading-tight whitespace-normal sm:flex-none sm:text-sm sm:whitespace-nowrap"
        :class="shared ? '' : 'bg-calendar-mint text-background hover:bg-calendar-mint/90'"
        :variant="shared ? 'ghost' : 'default'"
        :aria-pressed="!shared"
        @click="shared = false"
        >Meine Termine</Button
      >
      <Button
        class="h-auto min-h-9 min-w-0 flex-1 rounded-xl px-3 py-1.5 text-center text-xs leading-tight whitespace-normal sm:flex-none sm:text-sm sm:whitespace-nowrap"
        :class="shared ? 'bg-calendar-lilac text-background hover:bg-calendar-lilac/90' : ''"
        :variant="shared ? 'default' : 'ghost'"
        :aria-pressed="shared"
        @click="shared = true"
        >Kurse &amp; Veranstaltungen</Button
      >
    </div>
    <Button v-if="!shared" shape="pill" @click="$emit('create')"
      ><Plus aria-hidden="true" />Privater Termin</Button
    >
  </div>
</template>
