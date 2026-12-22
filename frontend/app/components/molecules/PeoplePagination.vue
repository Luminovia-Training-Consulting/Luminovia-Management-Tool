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
  <div class="flex justify-between gap-3 border-t border-hairline/80 p-4">
    <Button
      variant="outline"
      shape="pill"
      :disabled="disabled || offset === 0"
      @click="$emit('page', offset - accountLimit)"
      >Zurück</Button
    >
    <Button
      variant="outline"
      shape="pill"
      :disabled="disabled || offset + rowCount >= total || offset + accountLimit > 100000"
      @click="$emit('page', offset + accountLimit)"
      >Weiter</Button
    >
  </div>
</template>
