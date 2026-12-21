<script setup lang="ts">
import { ChevronLeft, ChevronRight, Plus } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
defineProps<{ label: string; day: string; monthly?: boolean }>()
const shared = defineModel<boolean>('shared', { required: true })
defineEmits<{ move: [number]; jump: [day: string]; create: []; toggle: [] }>()
</script>
<template>
  <div class="flex flex-wrap items-center justify-between gap-3">
    <h2 class="text-xl font-semibold tracking-tight" aria-live="polite">{{ label }}</h2>
    <div class="flex flex-wrap items-center gap-1">
      <Input
        type="date"
        class="w-auto max-w-full"
        :model-value="day"
        aria-label="Startdatum auswählen"
        @change="$emit('jump', ($event.target as HTMLInputElement).value)"
      />
      <Button
        variant="outline"
        size="icon"
        :aria-label="monthly ? 'Vorheriger Monat' : 'Vorherige Woche'"
        @click="$emit('move', -1)"
        ><ChevronLeft /></Button
      ><Button variant="outline" @click="$emit('move', 0)">Heute</Button
      ><Button
        variant="outline"
        size="icon"
        :aria-label="monthly ? 'Nächster Monat' : 'Nächste Woche'"
        @click="$emit('move', 1)"
        ><ChevronRight
      /></Button>
      <Button variant="outline" @click="$emit('toggle')">{{
        monthly ? 'Wochenansicht' : 'Monatsansicht'
      }}</Button>
    </div>
  </div>
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div
      role="group"
      aria-label="Kalenderansicht"
      class="inline-grid w-fit max-w-full grid-cols-[auto_auto] gap-1 rounded-xl border bg-secondary p-1"
    >
      <Button
        class="min-w-0 px-3 text-xs sm:text-sm"
        :variant="shared ? 'ghost' : 'default'"
        :aria-pressed="!shared"
        @click="shared = false"
        >Meine Termine</Button
      >
      <Button
        class="min-w-0 px-3 text-xs sm:text-sm"
        :variant="shared ? 'default' : 'ghost'"
        :aria-pressed="shared"
        @click="shared = true"
        >Kurse &amp; Veranstaltungen</Button
      >
    </div>
    <Button v-if="!shared" @click="$emit('create')"><Plus aria-hidden="true" />Privater Termin</Button>
  </div>
</template>
