<script setup lang="ts">
import Button from '~/components/ui/Button.vue'
defineProps<{ page: number; more: boolean; busy?: boolean }>()
defineEmits<{ previous: []; next: [] }>()
</script>
<template>
  <nav
    v-if="page > 1 || more"
    aria-label="Ergebnisseiten"
    class="flex flex-wrap items-center justify-between gap-3"
  >
    <Button :disabled="page === 1 || busy" variant="outline" shape="pill" @click="$emit('previous')"
      >Zurück</Button
    >
    <span aria-live="polite" class="text-sm text-muted-foreground tabular-nums">Seite {{ page }}</span>
    <Button :disabled="!more || busy" variant="outline" shape="pill" @click="$emit('next')">Weiter</Button>
  </nav>
</template>
