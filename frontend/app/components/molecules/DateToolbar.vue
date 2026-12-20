<script setup lang="ts">
import { ChevronLeft, ChevronRight } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
defineProps<{ label: string }>()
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
</template>
