<script setup lang="ts">
import Button from '~/components/ui/Button.vue'
defineProps<{ label: string }>()
</script>
<template>
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div>
      <h2 class="font-display text-xl font-bold tracking-tight">Die nächsten sieben Tage</h2>
      <p class="mt-1 text-sm text-muted-foreground">{{ label }}</p>
    </div>
    <Button as-child variant="outline" class="rounded-full"
      ><NuxtLink to="/calendar">Zum Kalender</NuxtLink></Button
    >
  </div>
</template>
