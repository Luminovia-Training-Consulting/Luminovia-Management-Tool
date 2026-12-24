<script setup lang="ts">
import Button from '~/components/ui/Button.vue'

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
    <Button
      variant="outline"
      shape="pill"
      :disabled="disabled || offset <= 0"
      @click="$emit('page', Math.max(0, offset - accountLimit))"
      >Zurück</Button
    >
    <span class="text-xs text-muted-foreground tabular-nums">
      {{ total ? `${offset + 1}–${offset + rowCount} von ${total}` : '0 Einträge' }}
    </span>
    <Button
      variant="outline"
      shape="pill"
      :disabled="disabled || offset + rowCount >= total || offset + accountLimit > 100000"
      @click="$emit('page', offset + accountLimit)"
      >Weiter</Button
    >
  </nav>
</template>
