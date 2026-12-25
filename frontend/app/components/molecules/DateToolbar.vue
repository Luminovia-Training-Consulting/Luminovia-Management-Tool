<script setup lang="ts">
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
      <UButton
        color="neutral"
        variant="outline"
        size="sm"
        square
        icon="i-lucide-chevron-left"
        class="size-11 min-h-11 justify-center rounded-xl bg-default lg:size-10 lg:min-h-10"
        :aria-label="monthly ? 'Vorheriger Monat' : 'Vorherige Woche'"
        @pointerenter="emit('prefetch', -1)"
        @focus="emit('prefetch', -1)"
        @click="$emit('move', -1)"
      /><UButton
        color="neutral"
        variant="outline"
        class="h-11 min-h-11 rounded-xl bg-default px-4 lg:h-10 lg:min-h-10"
        @click="$emit('move', 0)"
        >Heute</UButton
      ><UButton
        color="neutral"
        variant="outline"
        size="sm"
        square
        icon="i-lucide-chevron-right"
        class="size-11 min-h-11 justify-center rounded-xl bg-default lg:size-10 lg:min-h-10"
        :aria-label="monthly ? 'Nächster Monat' : 'Nächste Woche'"
        @pointerenter="emit('prefetch', 1)"
        @focus="emit('prefetch', 1)"
        @click="$emit('move', 1)"
      />
      <UInput
        type="date"
        class="w-auto max-w-full"
        :ui="{ base: 'h-11 min-h-11 rounded-xl bg-default lg:h-10 lg:min-h-10' }"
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
      <UButton
        :color="monthly ? 'primary' : 'neutral'"
        :variant="monthly ? 'solid' : 'ghost'"
        icon="i-lucide-calendar-days"
        class="h-auto min-h-11 min-w-0 justify-center rounded-xl px-3 py-1.5 text-xs whitespace-normal sm:text-sm sm:whitespace-nowrap lg:min-h-9"
        :aria-pressed="!!monthly"
        aria-label="Monatsansicht"
        @click="show(true)"
        >Monat</UButton
      >
      <UButton
        :color="monthly ? 'neutral' : 'primary'"
        :variant="monthly ? 'ghost' : 'solid'"
        icon="i-lucide-calendar-range"
        class="h-auto min-h-11 min-w-0 justify-center rounded-xl px-3 py-1.5 text-xs whitespace-normal sm:text-sm sm:whitespace-nowrap lg:min-h-9"
        :aria-pressed="!monthly"
        aria-label="Wochenansicht"
        @click="show(false)"
        >Woche</UButton
      >
    </div>
  </div>
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div
      role="group"
      aria-label="Kalenderansicht"
      class="flex w-full max-w-full flex-wrap gap-1 rounded-2xl border border-hairline bg-default/70 p-1 sm:inline-flex sm:w-fit"
    >
      <UButton
        :color="shared ? 'neutral' : 'primary'"
        :variant="shared ? 'ghost' : 'solid'"
        :class="shared ? '' : 'bg-calendar-mint text-inverted hover:bg-calendar-mint/90'"
        class="h-auto min-h-11 min-w-0 flex-1 justify-center rounded-xl px-3 py-1.5 text-center text-xs leading-tight whitespace-normal sm:flex-none sm:text-sm sm:whitespace-nowrap lg:min-h-9"
        :aria-pressed="!shared"
        @click="shared = false"
        >Meine Termine</UButton
      >
      <UButton
        :color="shared ? 'primary' : 'neutral'"
        :variant="shared ? 'solid' : 'ghost'"
        :class="shared ? 'bg-calendar-lilac text-inverted hover:bg-calendar-lilac/90' : ''"
        class="h-auto min-h-11 min-w-0 flex-1 justify-center rounded-xl px-3 py-1.5 text-center text-xs leading-tight whitespace-normal sm:flex-none sm:text-sm sm:whitespace-nowrap lg:min-h-9"
        :aria-pressed="shared"
        @click="shared = true"
        >Kurse &amp; Veranstaltungen</UButton
      >
    </div>
    <UButton
      v-if="!shared"
      color="primary"
      variant="solid"
      icon="i-lucide-plus"
      class="rounded-full"
      @click="$emit('create')"
      >Privater Termin</UButton
    >
  </div>
</template>
