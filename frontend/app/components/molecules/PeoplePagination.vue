<script setup lang="ts">
defineProps<{
  offset: number
  rowCount: number
  total: number
  accountLimit: number
  disabled: boolean
}>()

defineEmits<{
  page: [offset: number]
}>()
</script>

<template>
  <nav
    aria-label="Seitennavigation"
    class="flex flex-wrap items-center justify-between gap-3 border-t border-hairline/80 p-4"
  >
    <UButton
      color="neutral"
      variant="outline"
      class="rounded-full"
      :disabled="disabled || offset <= 0"
      @click="$emit('page', Math.max(0, offset - accountLimit))"
      >Zurück</UButton
    >
    <span class="text-xs text-muted-foreground tabular-nums">
      {{ total ? `${offset + 1}–${offset + rowCount} von ${total}` : '0 Einträge' }}
    </span>
    <UButton
      color="neutral"
      variant="outline"
      class="rounded-full"
      :disabled="disabled || offset + rowCount >= total || offset + accountLimit > 100000"
      @click="$emit('page', offset + accountLimit)"
      >Weiter</UButton
    >
  </nav>
</template>
