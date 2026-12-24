<script setup lang="ts">
defineProps<{ label: string }>()
</script>
<template>
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div>
      <h2 class="font-display text-xl font-bold tracking-tight">Die nächsten sieben Tage</h2>
      <p class="mt-1 text-sm text-muted-foreground">{{ label }}</p>
    </div>
    <UButton to="/calendar" color="neutral" variant="outline" class="rounded-full">Zum Kalender</UButton>
  </div>
</template>
