<script setup lang="ts">
defineProps<{ page: number; more: boolean; busy?: boolean }>()
defineEmits<{ previous: []; next: [] }>()
</script>
<template>
  <nav
    v-if="page > 1 || more"
    aria-label="Ergebnisseiten"
    class="flex flex-wrap items-center justify-between gap-3"
  >
    <UButton
      :disabled="page === 1 || busy"
      color="neutral"
      variant="outline"
      class="rounded-full"
      @click="$emit('previous')"
      >Zurück</UButton
    >
    <span aria-live="polite" class="text-sm text-muted-foreground tabular-nums">Seite {{ page }}</span>
    <UButton
      :disabled="!more || busy"
      color="neutral"
      variant="outline"
      class="rounded-full"
      @click="$emit('next')"
      >Weiter</UButton
    >
  </nav>
</template>
