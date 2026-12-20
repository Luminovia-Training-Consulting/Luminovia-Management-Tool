<script setup lang="ts">
import { ChevronLeft, ChevronRight } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
defineProps<{ label: string }>()
const shared = defineModel<boolean>('shared', { required: true })
defineEmits<{ move: [number] }>()
</script>
<template>
  <div class="flex flex-wrap items-center justify-between gap-3">
    <h2 class="text-xl font-semibold tracking-tight" aria-live="polite">{{ label }}</h2>
    <div class="flex items-center gap-1">
      <Button variant="outline" size="icon" aria-label="Vorherige Woche" @click="$emit('move', -1)"
        ><ChevronLeft /></Button
      ><Button variant="outline" @click="$emit('move', 0)">Heute</Button
      ><Button variant="outline" size="icon" aria-label="Nächste Woche" @click="$emit('move', 1)"
        ><ChevronRight
      /></Button>
    </div>
  </div>
  <div role="group" aria-label="Kalenderansicht" class="inline-grid w-fit max-w-full grid-cols-[auto_auto] gap-1 rounded-xl border bg-secondary p-1">
    <Button
      class="min-w-0 px-3 text-xs sm:text-sm"
      :variant="shared ? 'ghost' : 'default'"
      :aria-pressed="!shared"
      @click="shared = false"
      >Meine Termine</Button
    >
    <Button class="min-w-0 px-3 text-xs sm:text-sm" :variant="shared ? 'default' : 'ghost'" :aria-pressed="shared" @click="shared = true"
      >Kurse &amp; Veranstaltungen</Button
    >
  </div>
</template>
